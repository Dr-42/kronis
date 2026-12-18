use std::collections::{HashMap, HashSet};

use chrono::{Local, TimeZone, Timelike};
use kronis_core::{
    ActivityClusterPayload, ActivityTypePayload, KronisDb, MicroLabelPayload, Node,
    TimeBlockPayload,
};
use serde::{Deserialize, Serialize};

use crate::clustering::{rank_all_cluster_labels, ClusterLabelScore};
use crate::error::Result;
use crate::features::{FeatureVector, FeatureWindow};
use crate::fusion::{infer_motion_pattern, ContextSignals, MotionPattern};

pub const PHYSICAL_CLUSTER_VERSION: u32 = 2;
pub const PHYSICAL_DISTANCE_THRESHOLD: f64 = 1.45;
const MAX_CLUSTER_COOCCURRENCE_BLOCKS: usize = 300;
const CLUSTER_NODE_PREFIX: &str = "cluster:phys:";

/// Fixed physical feature weights so centroids remain comparable across batches, days, and devices.
pub fn normalize_physical_vector(f: &FeatureVector) -> Vec<f64> {
    // Windows built without accelerometer telemetry (e.g., HR/steps/app-only batches) have
    // accel_mag_mean == 0.0; keep dim[0] neutral (0.0) instead of collapsing them to -3.0.
    let accel_norm = if f.accel_mag_mean > 0.5 {
        ((f.accel_mag_mean - 9.81) / 2.0).clamp(-3.0, 4.0)
    } else {
        0.0
    };
    let hr_norm = if f.hr_mean > 0.0 {
        ((f.hr_mean - 68.0) / 25.0).clamp(-2.0, 4.0)
    } else {
        0.0
    };
    let hr_std_norm = if f.hr_mean > 0.0 {
        (f.hr_std / 10.0).clamp(0.0, 3.0)
    } else {
        0.0
    };
    vec![
        accel_norm,
        (f.accel_mag_std / 0.55).clamp(0.0, 5.0),
        (f.gyro_mag_mean / 0.25).clamp(0.0, 5.0),
        (f.gyro_mag_std / 0.15).clamp(0.0, 4.0),
        hr_norm,
        hr_std_norm,
        ((f.steps_count as f64) / 4.0).clamp(0.0, 5.0),
        f.worn_ratio.clamp(0.0, 1.0),
        f.screen_on_ratio.clamp(0.0, 1.0),
        if f.digital_absent { 1.0 } else { 0.0 },
    ]
}

fn euclidean_distance(a: &[f64], b: &[f64]) -> f64 {
    let len = a.len().min(b.len());
    if len == 0 {
        return f64::MAX;
    }
    let mut sum = 0.0_f64;
    for i in 0..len {
        let d = a[i] - b[i];
        sum += d * d;
    }
    sum.sqrt()
}

pub fn circadian_band_for_ms(ts_ms: i64) -> &'static str {
    let hour = Local
        .timestamp_millis_opt(ts_ms)
        .single()
        .map(|dt| dt.hour())
        .unwrap_or(12);
    match hour {
        5..=11 => "morning",
        12..=16 => "afternoon",
        17..=21 => "evening",
        _ => "night",
    }
}

pub fn normalize_app_group(active_app: Option<&str>) -> String {
    let Some(raw) = active_app.map(str::trim).filter(|s| !s.is_empty()) else {
        return "none".to_string();
    };
    let lower = raw.to_ascii_lowercase();
    if [
        "code",
        "vscode",
        "neovim",
        "nvim",
        "vim",
        "rustrover",
        "zed",
        "emacs",
        "helix",
        "antigravity",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return "ide".to_string();
    }
    if ["terminal", "konsole", "kitty", "alacritty", "wezterm", "foot"]
        .iter()
        .any(|k| lower.contains(k))
    {
        return "terminal".to_string();
    }
    if ["browser", "firefox", "chromium", "chrome", "brave", "zen-bin", "librewolf"]
        .iter()
        .any(|k| lower.contains(k))
    {
        return "browser".to_string();
    }
    if lower.contains("anki") {
        return "anki".to_string();
    }
    if ["pdf_reader", "study_reader", "okular", "zathura", "evince", "xreader", "calibre"]
        .iter()
        .any(|k| lower.contains(k))
    {
        return "reader".to_string();
    }
    if ["gaming", "steam", "hollow", "game", "lutris", "heroic", "retroarch"]
        .iter()
        .any(|k| lower.contains(k))
    {
        return "gaming".to_string();
    }
    if lower == "mobile_app" {
        return "mobile_app".to_string();
    }
    lower
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PersistentClusterMatch {
    pub cluster_id: String,
    pub distance: f64,
    pub stability: f64,
    pub sample_windows: usize,
    pub total_clusters: usize,
    pub created_new: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PatternMatchCandidate {
    pub label: String,
    pub score: f32,
    pub cluster_pmi_score: f64,
    pub p_label_given_cluster: f64,
    pub support_count: usize,
    pub evidence: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PatternSnapshot {
    pub cluster: PersistentClusterMatch,
    pub motion_pattern: MotionPattern,
    pub location_zone: String,
    pub active_app: Option<String>,
    pub active_app_group: String,
    pub circadian_band: String,
    pub digital_absent: bool,
    pub hr_mean: f64,
    pub steps_count: u64,
    pub state_signature: String,
    pub correlated_candidates: Vec<PatternMatchCandidate>,
    pub cooccurrence_pairs: usize,
}

/// Loads version-2 physical `ActivityCluster` nodes from `KronisDb`, matches or creates
/// the cluster for `latest_window`, and persists the updated centroid + window count.
pub fn update_persistent_cluster(
    db: &KronisDb,
    owner: &str,
    space: &str,
    latest_window: &FeatureWindow,
) -> Result<PersistentClusterMatch> {
    let vec_phys = normalize_physical_vector(&latest_window.features);
    let existing_nodes = db.list_nodes_by_kind("ActivityCluster", space)?;

    let mut clusters: Vec<(String, ActivityClusterPayload)> = existing_nodes
        .into_iter()
        .filter_map(|n| {
            let p = serde_json::from_value::<ActivityClusterPayload>(n.payload).ok()?;
            if p.version == PHYSICAL_CLUSTER_VERSION && p.centroid.len() == vec_phys.len() {
                Some((n.id, p))
            } else {
                None
            }
        })
        .collect();
    clusters.sort_by(|a, b| a.1.cluster_id.cmp(&b.1.cluster_id));

    let mut best_idx: Option<usize> = None;
    let mut best_dist = f64::MAX;
    for (idx, (_, payload)) in clusters.iter().enumerate() {
        let d = euclidean_distance(&vec_phys, &payload.centroid);
        if d < best_dist {
            best_dist = d;
            best_idx = Some(idx);
        }
    }

    let now = latest_window.end_ms;
    let total_before = clusters.len();
    if let Some(idx) = best_idx
        && best_dist <= PHYSICAL_DISTANCE_THRESHOLD
    {
        let (node_id, mut payload) = clusters.remove(idx);
        let prev_n = payload.sample_windows.max(1) as f64;
        // Exponentially bounded learning rate prevents old centroids from ossifying.
        let alpha = (1.0 / (prev_n + 1.0)).max(0.05);
        for (c, x) in payload.centroid.iter_mut().zip(vec_phys.iter()) {
            *c = *c * (1.0 - alpha) + (*x) * alpha;
        }
        payload.last_seen_ms = payload.last_seen_ms.max(now);
        payload.sample_windows += 1;
        let prev_mean_dist = ((1.0 / payload.stability.max(1e-6)) - 1.0).max(0.0);
        let new_mean_dist = prev_mean_dist * (1.0 - alpha) + best_dist * alpha;
        payload.stability = 1.0 / (1.0 + new_mean_dist);

        let node = Node {
            id: node_id,
            kind: "ActivityCluster".to_string(),
            space: space.to_string(),
            owner: owner.to_string(),
            created_at: payload.first_seen_ms,
            updated_at: now,
            deleted: false,
            payload: serde_json::to_value(&payload)?,
        };
        db.upsert_node(&node)?;

        return Ok(PersistentClusterMatch {
            cluster_id: payload.cluster_id,
            distance: best_dist,
            stability: payload.stability,
            sample_windows: payload.sample_windows,
            total_clusters: total_before,
            created_new: false,
        });
    }

    let next_index = clusters
        .iter()
        .filter_map(|(_, p)| {
            p.cluster_id
                .strip_prefix("cluster-phys-")
                .and_then(|s| s.parse::<usize>().ok())
        })
        .max()
        .map(|m| m + 1)
        .unwrap_or(0);
    let cluster_id = format!("cluster-phys-{next_index:04}");
    let node_id = format!("{CLUSTER_NODE_PREFIX}{next_index:04}");
    let payload = ActivityClusterPayload {
        cluster_id: cluster_id.clone(),
        first_seen_ms: latest_window.start_ms,
        last_seen_ms: now,
        centroid: vec_phys,
        stability: 1.0,
        sample_windows: 1,
        version: PHYSICAL_CLUSTER_VERSION,
    };
    let node = Node {
        id: node_id,
        kind: "ActivityCluster".to_string(),
        space: space.to_string(),
        owner: owner.to_string(),
        created_at: latest_window.start_ms,
        updated_at: now,
        deleted: false,
        payload: serde_json::to_value(&payload)?,
    };
    db.upsert_node(&node)?;

    Ok(PersistentClusterMatch {
        cluster_id,
        distance: 0.0,
        stability: 1.0,
        sample_windows: 1,
        total_clusters: total_before + 1,
        created_new: true,
    })
}

fn match_physical_cluster_readonly(
    clusters: &[ActivityClusterPayload],
    window: &FeatureWindow,
) -> Option<String> {
    if clusters.is_empty() {
        return None;
    }
    let vec_phys = normalize_physical_vector(&window.features);
    let mut best_id: Option<&str> = None;
    let mut best_dist = f64::MAX;
    for c in clusters {
        if c.version != PHYSICAL_CLUSTER_VERSION || c.centroid.len() != vec_phys.len() {
            continue;
        }
        let d = euclidean_distance(&vec_phys, &c.centroid);
        if d < best_dist {
            best_dist = d;
            best_id = Some(c.cluster_id.as_str());
        }
    }
    if best_dist <= PHYSICAL_DISTANCE_THRESHOLD * 1.25 {
        best_id.map(ToString::to_string)
    } else {
        None
    }
}

fn is_confirmed_source(source: &str) -> bool {
    !matches!(source, "seed" | "demo")
}

/// Evaluates persistent clusters, multi-channel `(cluster, context, circadian, health)` correlations,
/// and confirmed `TimeBlock` / `MicroLabel` history into ranked pattern match candidates.
pub fn evaluate_pattern_snapshot(
    db: &KronisDb,
    owner: &str,
    space: &str,
    windows: &[FeatureWindow],
    ctx: &ContextSignals,
    digital_absent: bool,
) -> Result<Option<PatternSnapshot>> {
    let Some(latest) = windows.last() else {
        return Ok(None);
    };
    let mut latest_with_digital = latest.clone();
    latest_with_digital.features.digital_absent = digital_absent;

    let cluster_match = update_persistent_cluster(db, owner, space, &latest_with_digital)?;

    let clusters: Vec<ActivityClusterPayload> = db
        .list_nodes_by_kind("ActivityCluster", space)?
        .into_iter()
        .filter_map(|n| serde_json::from_value::<ActivityClusterPayload>(n.payload).ok())
        .filter(|c| c.version == PHYSICAL_CLUSTER_VERSION)
        .collect();

    let mut activity_types: HashSet<String> = HashSet::new();
    for n in db.list_nodes_by_kind("ActivityType", space)? {
        if let Ok(at) = serde_json::from_value::<ActivityTypePayload>(n.payload) {
            activity_types.insert(at.name.to_ascii_lowercase());
        }
    }

    let mut block_nodes = db.list_nodes_by_kind("TimeBlock", space)?;
    block_nodes.sort_by_key(|b| std::cmp::Reverse(b.updated_at));

    let current_circadian = circadian_band_for_ms(latest.end_ms).to_string();
    let app_group = normalize_app_group(ctx.active_app.as_deref());
    let location_zone = ctx
        .location_zone
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("desk")
        .to_ascii_lowercase();

    let mut cooccurrences: Vec<(String, String)> = Vec::new();
    let mut seen_block_cluster_pairs: HashSet<(String, usize)> = HashSet::new();
    let mut circadian_hits: HashMap<String, usize> = HashMap::new();
    let mut app_hits: HashMap<String, usize> = HashMap::new();
    let mut confirmed_counts: HashMap<String, usize> = HashMap::new();
    let mut total_confirmed = 0usize;
    let active_app_lower = ctx
        .active_app
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);

    // Pair current rolling windows with overlapping historical/active blocks cleanly.
    let min_win_ms = windows.first().map(|w| w.start_ms).unwrap_or(latest.start_ms);
    let max_win_ms = latest.end_ms;

    let mut parsed_blocks: Vec<TimeBlockPayload> = Vec::with_capacity(MAX_CLUSTER_COOCCURRENCE_BLOCKS);
    for (idx, node) in block_nodes.into_iter().take(MAX_CLUSTER_COOCCURRENCE_BLOCKS).enumerate() {
        if let Ok(tb) = serde_json::from_value::<TimeBlockPayload>(node.payload) {
            if !is_confirmed_source(&tb.source) {
                continue;
            }
            let key = tb.activity_type.to_ascii_lowercase();
            *confirmed_counts.entry(key.clone()).or_insert(0) += 1;
            total_confirmed += 1;

            let mid_ms = tb
                .end_ms
                .map(|e| tb.start_ms + (e - tb.start_ms) / 2)
                .unwrap_or(tb.start_ms);
            if circadian_band_for_ms(mid_ms) == current_circadian {
                *circadian_hits.entry(key.clone()).or_insert(0) += 1;
            }

            let block_idx = parsed_blocks.len();
            for ev in &tb.evidence {
                if let Some(cid) = ev.strip_prefix("cluster:")
                    && seen_block_cluster_pairs.insert((cid.to_string(), block_idx))
                {
                    cooccurrences.push((cid.to_string(), tb.activity_type.clone()));
                }
                if !digital_absent
                    && let Some(ev_app) = ev.strip_prefix("app:")
                {
                    let ev_app_l = ev_app.trim().to_ascii_lowercase();
                    if ev_app_l == app_group
                        || active_app_lower
                            .as_deref()
                            .is_some_and(|cur| ev_app_l == cur)
                    {
                        *app_hits.entry(key.clone()).or_insert(0) += 1;
                    }
                }
            }
            let _ = idx;
            parsed_blocks.push(tb);
        }
    }

    for win in windows {
        let mut w_mod = win.clone();
        w_mod.features.digital_absent = digital_absent;
        if let Some(cid) = match_physical_cluster_readonly(&clusters, &w_mod) {
            for (block_idx, tb) in parsed_blocks.iter().enumerate() {
                let b_end = tb.end_ms.unwrap_or(i64::MAX);
                if tb.start_ms < w_mod.end_ms
                    && b_end > w_mod.start_ms
                    && max_win_ms >= min_win_ms
                    && seen_block_cluster_pairs.insert((cid.clone(), block_idx))
                {
                    cooccurrences.push((cid.clone(), tb.activity_type.clone()));
                }
            }
        }
    }

    // Positive MicroLabel confirmations also enrich cluster/context co-occurrence memory.
    let micro_nodes = db.list_nodes_by_kind("MicroLabel", space)?;
    let mut zone_label_hits: HashMap<String, usize> = HashMap::new();
    for n in micro_nodes {
        if let Ok(ml) = serde_json::from_value::<MicroLabelPayload>(n.payload)
            && !ml.is_negative
            && ml.context.to_ascii_lowercase().contains(&location_zone)
        {
            *zone_label_hits.entry(ml.label.to_ascii_lowercase()).or_insert(0) += 1;
        }
    }

    let ranked_by_cluster: HashMap<String, Vec<ClusterLabelScore>> =
        rank_all_cluster_labels(&cooccurrences);
    let cluster_scores = ranked_by_cluster
        .get(&cluster_match.cluster_id)
        .cloned()
        .unwrap_or_default();
    let cluster_distinct_labels = cluster_scores.len();
    let cluster_is_catchall = cluster_distinct_labels >= 5
        || clusters
            .iter()
            .find(|c| c.cluster_id == cluster_match.cluster_id)
            .is_some_and(|c| c.centroid.first().copied().unwrap_or(0.0) <= -2.5 && c.sample_windows > 500);

    let mut candidate_map: HashMap<String, PatternMatchCandidate> = HashMap::new();
    for cs in &cluster_scores {
        if !activity_types.is_empty() && !activity_types.contains(&cs.label.to_ascii_lowercase()) {
            // Keep canonical known labels or custom confirmed labels regardless.
        }
        let key = cs.label.to_ascii_lowercase();
        let circ_bonus = (*circadian_hits.get(&key).unwrap_or(&0) as f32).min(5.0) * 0.03;
        let zone_bonus = (*zone_label_hits.get(&key).unwrap_or(&0) as f32).min(4.0) * 0.04;
        let app_bonus = (*app_hits.get(&key).unwrap_or(&0) as f32).min(4.0) * 0.07;
        // Catch-all sedentary / legacy missing-IMU clusters (many distinct labels, low PMI) must
        // stay weakly calibrated so they cannot emit confident false-switch priors into Laya.
        let discriminative = clusters.len() > 1
            && !cluster_is_catchall
            && cs.score > 0.12
            && cs.cooccurrence_count >= 2;
        let base_conf = if discriminative {
            (0.38
                + (cs.p_label_given_cluster as f32) * 0.42
                + (cs.score.clamp(0.0, 2.0) as f32) * 0.06
                + circ_bonus
                + zone_bonus
                + app_bonus)
                .clamp(0.20, 0.96)
        } else {
            (0.20
                + (cs.p_label_given_cluster as f32) * 0.10
                + circ_bonus * 0.4
                + zone_bonus * 0.4
                + app_bonus)
                .clamp(0.18, 0.62)
        };

        let mut evidence = vec![
            format!("cluster:{}", cluster_match.cluster_id),
            format!(
                "corr:p={:.2},pmi={:.2},n={}",
                cs.p_label_given_cluster, cs.score, cs.cooccurrence_count
            ),
            format!("circadian:{current_circadian}"),
        ];
        if app_bonus > 0.0 {
            evidence.push(format!("app:{app_group}"));
        }
        if zone_bonus > 0.0 {
            evidence.push(format!("zone:{location_zone}"));
        }

        candidate_map.insert(
            key,
            PatternMatchCandidate {
                label: cs.label.clone(),
                score: base_conf,
                cluster_pmi_score: cs.score,
                p_label_given_cluster: cs.p_label_given_cluster,
                support_count: cs.cooccurrence_count,
                evidence,
            },
        );
    }

    // Add app-specific priors even when a confirmed app->activity association hasn't clustered separately yet.
    if !digital_absent && !app_hits.is_empty() {
        let total_app_hits: usize = app_hits.values().sum();
        for (label_lower, hit_cnt) in &app_hits {
            if *hit_cnt == 0 || candidate_map.contains_key(label_lower) {
                continue;
            }
            let frac = (*hit_cnt as f32) / (total_app_hits.max(1) as f32);
            let prior = (0.34 + frac * 0.34).clamp(0.34, 0.68);
            candidate_map.insert(
                label_lower.clone(),
                PatternMatchCandidate {
                    label: label_lower.clone(),
                    score: prior,
                    cluster_pmi_score: 0.25,
                    p_label_given_cluster: frac as f64,
                    support_count: *hit_cnt,
                    evidence: vec![
                        format!("cluster:{}", cluster_match.cluster_id),
                        format!("app:{app_group}"),
                        format!("app_habit:{app_group}_x{hit_cnt}"),
                    ],
                },
            );
        }
    }

    // Add pure circadian + habit priors as low/medium Propose priors when no direct cluster co-occurrence exists yet.
    if total_confirmed >= 3 {
        for (label_lower, circ_cnt) in &circadian_hits {
            if *circ_cnt < 2 || candidate_map.contains_key(label_lower) {
                continue;
            }
            let freq = *confirmed_counts.get(label_lower).unwrap_or(circ_cnt);
            let prior = (0.22 + ((*circ_cnt as f32) / (total_confirmed as f32)) * 0.24).clamp(0.20, 0.44);
            candidate_map.insert(
                label_lower.clone(),
                PatternMatchCandidate {
                    label: label_lower.clone(),
                    score: prior,
                    cluster_pmi_score: 0.0,
                    p_label_given_cluster: 0.0,
                    support_count: freq,
                    evidence: vec![
                        format!("cluster:{}", cluster_match.cluster_id),
                        format!("habit:{current_circadian}_x{circ_cnt}"),
                    ],
                },
            );
        }
    }

    let mut correlated_candidates: Vec<PatternMatchCandidate> =
        candidate_map.into_values().collect();
    correlated_candidates.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.support_count.cmp(&a.support_count))
            .then_with(|| a.label.cmp(&b.label))
    });
    correlated_candidates.truncate(6);

    let motion_pattern = ctx
        .motion_hint
        .unwrap_or_else(|| infer_motion_pattern(&latest_with_digital.features));

    let state_signature = format!(
        "{}|{}|{}|{}|{}",
        cluster_match.cluster_id, app_group, location_zone, digital_absent, current_circadian
    );

    Ok(Some(PatternSnapshot {
        cluster: cluster_match,
        motion_pattern,
        location_zone,
        active_app: ctx.active_app.clone(),
        active_app_group: app_group,
        circadian_band: current_circadian,
        digital_absent,
        hr_mean: latest.features.hr_mean,
        steps_count: latest.features.steps_count,
        state_signature,
        correlated_candidates,
        cooccurrence_pairs: cooccurrences.len(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kronis_core::types::new_uuid_v7;

    fn sample_window(start_ms: i64, accel_std: f64, gyro_mean: f64, hr: f64, steps: u64) -> FeatureWindow {
        FeatureWindow {
            start_ms,
            end_ms: start_ms + 5_000,
            event_count: 10,
            features: FeatureVector {
                accel_mag_mean: 9.81 + accel_std * 0.2,
                accel_mag_std: accel_std,
                accel_mag_max: 9.81 + accel_std,
                accel_mag_zcr: 0.15,
                gyro_mag_mean: gyro_mean,
                gyro_mag_std: gyro_mean * 0.3,
                hr_mean: hr,
                hr_std: 1.5,
                steps_count: steps,
                worn_ratio: 1.0,
                screen_on_ratio: 0.8,
                digital_absent: false,
            },
        }
    }

    #[test]
    fn persistent_clusters_reuse_same_id_across_separate_evaluations() {
        let db = KronisDb::open_in_memory().expect("db");
        db.seed_day_one("dr42", "private").expect("seed");

        let desk_w1 = sample_window(10_000, 0.09, 0.09, 68.0, 0);
        let gym_w = sample_window(20_000, 2.2, 1.4, 148.0, 18);
        let desk_w2 = sample_window(30_000, 0.10, 0.08, 69.0, 0);

        let m1 = update_persistent_cluster(&db, "dr42", "private", &desk_w1).expect("m1");
        assert!(m1.created_new);
        assert_eq!(m1.cluster_id, "cluster-phys-0000");

        let m2 = update_persistent_cluster(&db, "dr42", "private", &gym_w).expect("m2");
        assert!(m2.created_new);
        assert_eq!(m2.cluster_id, "cluster-phys-0001");

        let m3 = update_persistent_cluster(&db, "dr42", "private", &desk_w2).expect("m3");
        assert!(!m3.created_new);
        assert_eq!(m3.cluster_id, "cluster-phys-0000");
        assert_eq!(m3.sample_windows, 2);
    }

    #[test]
    fn pattern_snapshot_correlates_clusters_with_confirmed_timeblocks() {
        let db = KronisDb::open_in_memory().expect("db");
        db.seed_day_one("dr42", "private").expect("seed");

        let w1 = sample_window(100_000, 0.08, 0.09, 66.0, 0);
        let w2 = sample_window(102_500, 0.09, 0.10, 67.0, 0);
        let first_match = update_persistent_cluster(&db, "dr42", "private", &w1).expect("first");

        // Record confirmed study block overlapping w1..w2 and tagged with cluster evidence.
        let tb = TimeBlockPayload {
            start_ms: 95_000,
            end_ms: Some(115_000),
            activity_type: "study.pathology".to_string(),
            title: "Pathology Study".to_string(),
            source: "manual".to_string(),
            confidence: None,
            evidence: vec![format!("cluster:{}", first_match.cluster_id)],
        };
        let node = Node {
            id: new_uuid_v7(),
            kind: "TimeBlock".to_string(),
            space: "private".to_string(),
            owner: "dr42".to_string(),
            created_at: 95_000,
            updated_at: 115_000,
            deleted: false,
            payload: serde_json::to_value(&tb).expect("json"),
        };
        db.upsert_node(&node).expect("upsert tb");

        let ctx = ContextSignals {
            location_zone: Some("cytology_lab".to_string()),
            active_app: Some("pdf_reader".to_string()),
            is_night: false,
            nearby_tools: Vec::new(),
            motion_hint: None,
        };
        let snap = evaluate_pattern_snapshot(&db, "dr42", "private", &[w1, w2], &ctx, false)
            .expect("snap")
            .expect("some");

        assert_eq!(snap.cluster.cluster_id, first_match.cluster_id);
        assert_eq!(snap.active_app_group, "reader");
        assert!(snap
            .correlated_candidates
            .iter()
            .any(|c| c.label == "study.pathology" && c.p_label_given_cluster > 0.9));
    }
}
