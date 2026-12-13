use std::collections::HashMap;

use kronis_core::{ActivityClusterPayload, KronisDb};
use serde::{Deserialize, Serialize};

use crate::error::{AiError, Result};
use crate::features::FeatureWindow;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StandardizationParams {
    pub means: Vec<f64>,
    pub stds: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClusterAssignment {
    pub window_index: usize,
    pub cluster_id: String,
    pub distance: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClusteringResult {
    pub clusters: Vec<ActivityClusterPayload>,
    pub assignments: Vec<ClusterAssignment>,
    pub standardization: StandardizationParams,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ClusterLabelScore {
    pub cluster_id: String,
    pub label: String,
    pub score: f64,
    pub p_label_given_cluster: f64,
    pub p_cluster_given_label: f64,
    pub p_cluster: f64,
    pub cooccurrence_count: usize,
}

/// Z-score standardizes feature vectors column-wise.
/// Constant columns (`std < 1e-9`) keep `std = 1.0` to avoid division by zero.
pub fn standardize_vectors(vectors: &[Vec<f64>]) -> (Vec<Vec<f64>>, StandardizationParams) {
    if vectors.is_empty() {
        return (
            Vec::new(),
            StandardizationParams {
                means: Vec::new(),
                stds: Vec::new(),
            },
        );
    }

    let dims = vectors[0].len();
    let n = vectors.len() as f64;
    let mut means = vec![0.0_f64; dims];
    for v in vectors {
        for (j, &val) in v.iter().enumerate().take(dims) {
            means[j] += val;
        }
    }
    for m in &mut means {
        *m /= n;
    }

    let mut stds = vec![0.0_f64; dims];
    for v in vectors {
        for (j, &val) in v.iter().enumerate().take(dims) {
            let d = val - means[j];
            stds[j] += d * d;
        }
    }
    for s in &mut stds {
        let std_val = (*s / n).sqrt();
        *s = if std_val < 1e-9 { 1.0 } else { std_val };
    }

    let standardized = vectors
        .iter()
        .map(|v| {
            v.iter()
                .enumerate()
                .take(dims)
                .map(|(j, &val)| (val - means[j]) / stds[j])
                .collect()
        })
        .collect();

    (standardized, StandardizationParams { means, stds })
}

fn euclidean_distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b.iter())
        .map(|(x, y)| {
            let d = x - y;
            d * d
        })
        .sum::<f64>()
        .sqrt()
}

struct LeaderAccumulator {
    cluster_id: String,
    centroid: Vec<f64>,
    first_seen_ms: i64,
    last_seen_ms: i64,
    sample_windows: usize,
    total_distance: f64,
}

/// Runs Z-score standardization + sequential leader clustering over `windows`,
/// producing versioned `ActivityClusterPayload`s and per-window assignments.
pub fn cluster_windows(
    windows: &[FeatureWindow],
    threshold: f64,
    version: u32,
) -> Result<ClusteringResult> {
    if threshold <= 0.0 || !threshold.is_finite() {
        return Err(AiError::InvalidConfig(
            "clustering threshold must be positive and finite".into(),
        ));
    }
    if windows.is_empty() {
        return Ok(ClusteringResult {
            clusters: Vec::new(),
            assignments: Vec::new(),
            standardization: StandardizationParams {
                means: Vec::new(),
                stds: Vec::new(),
            },
        });
    }

    let raw_vectors: Vec<Vec<f64>> = windows.iter().map(|w| w.features.as_vec()).collect();
    let (z_vectors, standardization) = standardize_vectors(&raw_vectors);

    let mut leaders: Vec<LeaderAccumulator> = Vec::new();
    let mut assignments = Vec::with_capacity(windows.len());

    for (idx, (win, z)) in windows.iter().zip(z_vectors.iter()).enumerate() {
        let mut best_leader: Option<(usize, f64)> = None;
        for (l_idx, leader) in leaders.iter().enumerate() {
            let dist = euclidean_distance(&leader.centroid, z);
            if dist <= threshold && best_leader.is_none_or(|(_, best_d)| dist < best_d) {
                best_leader = Some((l_idx, dist));
            }
        }

        if let Some((l_idx, dist)) = best_leader {
            let leader = &mut leaders[l_idx];
            let prev_n = leader.sample_windows as f64;
            let next_n = (leader.sample_windows + 1) as f64;
            for (c, &z_val) in leader.centroid.iter_mut().zip(z.iter()) {
                *c = (*c * prev_n + z_val) / next_n;
            }
            leader.sample_windows += 1;
            leader.first_seen_ms = leader.first_seen_ms.min(win.start_ms);
            leader.last_seen_ms = leader.last_seen_ms.max(win.end_ms);
            leader.total_distance += dist;

            assignments.push(ClusterAssignment {
                window_index: idx,
                cluster_id: leader.cluster_id.clone(),
                distance: dist,
            });
        } else {
            let cluster_id = format!("cluster-v{version}-{:04}", leaders.len());
            leaders.push(LeaderAccumulator {
                cluster_id: cluster_id.clone(),
                centroid: z.clone(),
                first_seen_ms: win.start_ms,
                last_seen_ms: win.end_ms,
                sample_windows: 1,
                total_distance: 0.0,
            });
            assignments.push(ClusterAssignment {
                window_index: idx,
                cluster_id,
                distance: 0.0,
            });
        }
    }

    let clusters = leaders
        .into_iter()
        .map(|l| {
            let mean_dist = l.total_distance / (l.sample_windows as f64);
            let stability = 1.0 / (1.0 + mean_dist);
            ActivityClusterPayload {
                cluster_id: l.cluster_id,
                first_seen_ms: l.first_seen_ms,
                last_seen_ms: l.last_seen_ms,
                centroid: l.centroid,
                stability,
                sample_windows: l.sample_windows,
                version,
            }
        })
        .collect();

    Ok(ClusteringResult {
        clusters,
        assignments,
        standardization,
    })
}

/// Computes the graph-correlated naming score:
/// `P(label|cluster) * ln(P(cluster|label) / P(cluster))`
/// from `(cluster_id, label)` co-occurrence pairs.
pub fn rank_all_cluster_labels(
    cooccurrences: &[(String, String)],
) -> HashMap<String, Vec<ClusterLabelScore>> {
    let total = cooccurrences.len();
    if total == 0 {
        return HashMap::new();
    }

    let mut cluster_counts: HashMap<&str, usize> = HashMap::new();
    let mut label_counts: HashMap<&str, usize> = HashMap::new();
    let mut pair_counts: HashMap<(&str, &str), usize> = HashMap::new();

    for (cluster_id, label) in cooccurrences {
        *cluster_counts.entry(cluster_id.as_str()).or_insert(0) += 1;
        *label_counts.entry(label.as_str()).or_insert(0) += 1;
        *pair_counts
            .entry((cluster_id.as_str(), label.as_str()))
            .or_insert(0) += 1;
    }

    let n = total as f64;
    let mut grouped: HashMap<String, Vec<ClusterLabelScore>> = HashMap::new();

    for ((cluster_id, label), count) in pair_counts {
        let c_count = cluster_counts[cluster_id] as f64;
        let l_count = label_counts[label] as f64;
        let co_count = count as f64;

        let p_label_given_cluster = co_count / c_count;
        let p_cluster_given_label = co_count / l_count;
        let p_cluster = c_count / n;
        let ratio = (p_cluster_given_label / p_cluster).max(1e-12);
        let score = p_label_given_cluster * ratio.ln();

        grouped
            .entry(cluster_id.to_string())
            .or_default()
            .push(ClusterLabelScore {
                cluster_id: cluster_id.to_string(),
                label: label.to_string(),
                score,
                p_label_given_cluster,
                p_cluster_given_label,
                p_cluster,
                cooccurrence_count: count,
            });
    }

    for scores in grouped.values_mut() {
        scores.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.label.cmp(&b.label))
        });
    }

    grouped
}

pub fn rank_labels_for_cluster(
    cooccurrences: &[(String, String)],
    cluster_id: &str,
) -> Vec<ClusterLabelScore> {
    rank_all_cluster_labels(cooccurrences)
        .remove(cluster_id)
        .unwrap_or_default()
}

/// Correlates clustered sensor windows against `TimeBlock` nodes in `KronisDb`
/// and ranks candidate labels for each cluster using `P(label|cluster) * ln(P(cluster|label) / P(cluster))`.
pub fn correlate_clusters_with_graph(
    db: &KronisDb,
    space: &str,
    windows: &[FeatureWindow],
    assignments: &[ClusterAssignment],
) -> Result<HashMap<String, Vec<ClusterLabelScore>>> {
    if windows.is_empty() || assignments.is_empty() {
        return Ok(HashMap::new());
    }
    let min_ms = windows.iter().map(|w| w.start_ms).min().unwrap_or(0);
    let max_ms = windows.iter().map(|w| w.end_ms).max().unwrap_or(0);
    let blocks = db.query_timeblocks_overlapping(min_ms, max_ms, space)?;

    let mut pairs = Vec::new();
    for a in assignments {
        let Some(win) = windows.get(a.window_index) else {
            continue;
        };
        for b in &blocks {
            let b_end = b.payload.end_ms.unwrap_or(i64::MAX);
            if b.payload.start_ms < win.end_ms && b_end > win.start_ms {
                pairs.push((a.cluster_id.clone(), b.payload.activity_type.clone()));
            }
        }
    }

    Ok(rank_all_cluster_labels(&pairs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::FeatureVector;

    fn make_window(start_ms: i64, accel_mean: f64, accel_std: f64, hr: f64) -> FeatureWindow {
        FeatureWindow {
            start_ms,
            end_ms: start_ms + 5_000,
            event_count: 10,
            features: FeatureVector {
                accel_mag_mean: accel_mean,
                accel_mag_std: accel_std,
                accel_mag_max: accel_mean + accel_std,
                accel_mag_zcr: 0.2,
                gyro_mag_mean: accel_std * 0.5,
                gyro_mag_std: 0.05,
                hr_mean: hr,
                hr_std: 1.0,
                steps_count: if accel_std > 1.0 { 10 } else { 0 },
                worn_ratio: 1.0,
                screen_on_ratio: 0.0,
                digital_absent: true,
            },
        }
    }

    #[test]
    fn leader_clustering_separates_distinct_regimes() {
        let windows = vec![
            make_window(0, 9.8, 0.05, 64.0),
            make_window(2_500, 9.82, 0.06, 65.0),
            make_window(5_000, 9.79, 0.04, 63.0),
            make_window(10_000, 13.5, 3.2, 148.0),
            make_window(12_500, 13.8, 3.4, 152.0),
            make_window(15_000, 13.4, 3.1, 149.0),
        ];

        let res = cluster_windows(&windows, 1.5, 1).expect("cluster");
        assert_eq!(res.clusters.len(), 2);
        assert_eq!(res.assignments.len(), 6);
        assert_eq!(res.clusters[0].version, 1);
        assert_eq!(res.clusters[0].sample_windows, 3);
        assert_eq!(res.clusters[1].sample_windows, 3);
        assert_ne!(res.assignments[0].cluster_id, res.assignments[3].cluster_id);
    }

    #[test]
    fn graph_correlated_naming_formula_prefers_specific_label() {
        // Cluster A strongly correlates with clinical.microscopy; Cluster B with workout.
        let mut pairs = Vec::new();
        for _ in 0..8 {
            pairs.push(("cluster-a".to_string(), "clinical.microscopy".to_string()));
        }
        for _ in 0..2 {
            pairs.push(("cluster-a".to_string(), "break.rest".to_string()));
        }
        for _ in 0..10 {
            pairs.push(("cluster-b".to_string(), "workout".to_string()));
        }
        for _ in 0..4 {
            pairs.push(("cluster-b".to_string(), "break.rest".to_string()));
        }

        let ranked_a = rank_labels_for_cluster(&pairs, "cluster-a");
        assert_eq!(ranked_a[0].label, "clinical.microscopy");
        // Verify exact formula P(label|cluster) * ln(P(cluster|label) / P(cluster))
        // P(micro|A) = 8/10 = 0.8, P(A|micro) = 8/8 = 1.0, P(A) = 10/24
        let expected = 0.8_f64 * (1.0_f64 / (10.0_f64 / 24.0_f64)).ln();
        assert!((ranked_a[0].score - expected).abs() < 1e-9);
    }
}
