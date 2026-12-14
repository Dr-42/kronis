use std::collections::{HashMap, HashSet};

use kronis_core::{ActivityTypePayload, InferenceBand, InferencePayload, KronisDb};
use serde::{Deserialize, Serialize};

use crate::fusion::{fuse_evidence, ContextSignals, FusionCandidate, MotionPattern};
use crate::pattern::PatternSnapshot;
use crate::scorer::DecisionScorer;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum DecisionBackendKind {
    #[default]
    PatternFusion,
    SystemOneHttp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PatternPriorDto {
    pub label: String,
    pub prior_score: f32,
    pub support_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SystemOneStatePacket {
    pub cluster_id: String,
    pub cluster_stability: f64,
    pub motion_pattern: MotionPattern,
    pub location_zone: String,
    pub active_app: Option<String>,
    pub active_app_group: String,
    pub circadian_band: String,
    pub digital_absent: bool,
    pub hr_mean: f64,
    pub steps_count: u64,
    pub active_block: Option<String>,
    pub pattern_priors: Vec<PatternPriorDto>,
    pub recent_rejections: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SystemOneChoiceOption {
    pub label: String,
    #[serde(default)]
    pub context_group: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SystemOneDecisionRequest {
    #[serde(default)]
    pub model: Option<String>,
    pub state: SystemOneStatePacket,
    pub choices: Vec<SystemOneChoiceOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SystemOneChoiceScore {
    pub label: String,
    pub probability: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SystemOneDecisionResponse {
    pub choice: String,
    pub confidence: f32,
    #[serde(default)]
    pub scores: Vec<SystemOneChoiceScore>,
    #[serde(default)]
    pub model_version: Option<String>,
    #[serde(default)]
    pub evidence: Vec<String>,
}

pub fn load_choice_options(db: &KronisDb, space: &str) -> Vec<SystemOneChoiceOption> {
    let Ok(nodes) = db.list_nodes_by_kind("ActivityType", space) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for n in nodes {
        if let Ok(at) = serde_json::from_value::<ActivityTypePayload>(n.payload) {
            let trimmed = at.name.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("unknown") {
                continue;
            }
            if seen.insert(trimmed.to_ascii_lowercase()) {
                out.push(SystemOneChoiceOption {
                    label: trimmed.to_string(),
                    context_group: at.context_group,
                });
            }
        }
    }
    out.sort_by(|a, b| a.label.cmp(&b.label));
    out
}

pub fn build_system_one_request(
    model: Option<String>,
    snapshot: &PatternSnapshot,
    active_block: Option<&str>,
    choices: Vec<SystemOneChoiceOption>,
    recent_rejections: &HashSet<String>,
) -> SystemOneDecisionRequest {
    let mut rej: Vec<String> = recent_rejections.iter().cloned().collect();
    rej.sort();
    SystemOneDecisionRequest {
        model,
        state: SystemOneStatePacket {
            cluster_id: snapshot.cluster.cluster_id.clone(),
            cluster_stability: snapshot.cluster.stability,
            motion_pattern: snapshot.motion_pattern,
            location_zone: snapshot.location_zone.clone(),
            active_app: snapshot.active_app.clone(),
            active_app_group: snapshot.active_app_group.clone(),
            circadian_band: snapshot.circadian_band.clone(),
            digital_absent: snapshot.digital_absent,
            hr_mean: snapshot.hr_mean,
            steps_count: snapshot.steps_count,
            active_block: active_block.map(ToString::to_string),
            pattern_priors: snapshot
                .correlated_candidates
                .iter()
                .map(|c| PatternPriorDto {
                    label: c.label.clone(),
                    prior_score: c.score,
                    support_count: c.support_count,
                })
                .collect(),
            recent_rejections: rej,
        },
        choices,
    }
}

/// Fuses Stage-1 pattern matches, rule-based contextual fusion, and an optional external
/// FOSS System-1 response through `DecisionScorer` negative-feedback calibration.
pub fn score_decision_candidates(
    snapshot: &PatternSnapshot,
    features: &crate::features::FeatureVector,
    ctx: &ContextSignals,
    external_response: Option<&SystemOneDecisionResponse>,
    scorer: &DecisionScorer,
    recently_rejected: &HashSet<String>,
) -> InferencePayload {
    let mut merged: HashMap<String, FusionCandidate> = HashMap::new();

    // 1. Seed with Stage-1 cluster + habit correlation candidates.
    for p in &snapshot.correlated_candidates {
        let key = p.label.to_ascii_lowercase();
        merged.insert(
            key,
            FusionCandidate {
                label: p.label.clone(),
                confidence: p.score,
                evidence: p.evidence.clone(),
                rule_id: "stage1.pattern.cluster".to_string(),
            },
        );
    }

    // 2. Merge deterministic context rules so cold-start works before habit samples accumulate.
    for rule_cand in fuse_evidence(features, ctx) {
        let key = rule_cand.label.to_ascii_lowercase();
        let mut ev = rule_cand.evidence.clone();
        let cluster_tag = format!("cluster:{}", snapshot.cluster.cluster_id);
        if !ev.contains(&cluster_tag) {
            ev.insert(0, cluster_tag);
        }
        match merged.get_mut(&key) {
            Some(existing) if existing.confidence < rule_cand.confidence => {
                // Combine rule evidence + Stage-1 cluster correlation when both agree!
                let mut combined_ev = existing.evidence.clone();
                for item in ev {
                    if !combined_ev.contains(&item) {
                        combined_ev.push(item);
                    }
                }
                let boosted = (rule_cand.confidence.max(existing.confidence) + 0.04).min(0.97);
                existing.confidence = boosted;
                existing.evidence = combined_ev;
                existing.rule_id = format!("{}+{}", existing.rule_id, rule_cand.rule_id);
            }
            Some(existing) => {
                for item in ev {
                    if !existing.evidence.contains(&item) {
                        existing.evidence.push(item);
                    }
                }
            }
            None => {
                merged.insert(
                    key,
                    FusionCandidate {
                        label: rule_cand.label,
                        confidence: rule_cand.confidence,
                        evidence: ev,
                        rule_id: rule_cand.rule_id,
                    },
                );
            }
        }
    }

    // 3. Apply external FOSS System-1 choice probabilities when provided.
    let mut active_scorer = scorer.clone();
    if let Some(ext) = external_response {
        if let Some(mv) = ext.model_version.as_deref().filter(|s| !s.trim().is_empty()) {
            active_scorer.model_version = mv.to_string();
        } else {
            active_scorer.model_version = "kronis-systemone-http-v1".to_string();
        }
        let mut ext_candidates: Vec<(String, f32)> = Vec::new();
        if !ext.choice.trim().is_empty() && !ext.choice.eq_ignore_ascii_case("unknown") {
            ext_candidates.push((ext.choice.clone(), ext.confidence.clamp(0.0, 1.0)));
        }
        for s in &ext.scores {
            if !s.label.trim().is_empty() && !s.label.eq_ignore_ascii_case("unknown") {
                ext_candidates.push((s.label.clone(), s.probability.clamp(0.0, 1.0)));
            }
        }
        for (lbl, prob) in ext_candidates {
            let key = lbl.to_ascii_lowercase();
            let mut ev = vec![
                format!("cluster:{}", snapshot.cluster.cluster_id),
                format!("systemone:{:.2}", prob),
            ];
            for e in &ext.evidence {
                if !ev.contains(e) {
                    ev.push(e.clone());
                }
            }
            match merged.get_mut(&key) {
                Some(existing) => {
                    // Blend Stage-1 prior gently with the System-1 forward pass.
                    existing.confidence = (prob * 0.78 + existing.confidence * 0.22).clamp(0.0, 0.99);
                    for item in ev {
                        if !existing.evidence.contains(&item) {
                            existing.evidence.push(item);
                        }
                    }
                    existing.rule_id = "systemone.calibrated".to_string();
                }
                None => {
                    merged.insert(
                        key,
                        FusionCandidate {
                            label: lbl,
                            confidence: prob,
                            evidence: ev,
                            rule_id: "systemone.choice".to_string(),
                        },
                    );
                }
            }
        }
    }

    let mut ranked: Vec<FusionCandidate> = merged.into_values().collect();
    ranked.sort_by(|a, b| {
        b.confidence
            .partial_cmp(&a.confidence)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.label.cmp(&b.label))
    });

    for cand in &ranked {
        if recently_rejected.contains(&cand.label.to_ascii_lowercase()) {
            continue;
        }
        let scored = active_scorer.score_candidate(cand, &snapshot.location_zone);
        if scored.band != InferenceBand::Suppress && !scored.label.eq_ignore_ascii_case("unknown") {
            return scored;
        }
    }

    ranked
        .first()
        .map(|c| active_scorer.score_candidate(c, &snapshot.location_zone))
        .unwrap_or(InferencePayload {
            label: "unknown".to_string(),
            confidence: 0.0,
            evidence: vec![
                format!("cluster:{}", snapshot.cluster.cluster_id),
                "fallback:suppressed".to_string(),
            ],
            band: InferenceBand::Suppress,
            model_version: active_scorer.model_version,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::FeatureVector;
    use crate::pattern::{PatternMatchCandidate, PersistentClusterMatch};
    use crate::scorer::FeedbackRecord;

    fn dummy_snapshot() -> PatternSnapshot {
        PatternSnapshot {
            cluster: PersistentClusterMatch {
                cluster_id: "cluster-phys-0000".to_string(),
                distance: 0.12,
                stability: 0.91,
                sample_windows: 8,
                total_clusters: 2,
                created_new: false,
            },
            motion_pattern: MotionPattern::FineManualWork,
            location_zone: "cytology_lab".to_string(),
            active_app: None,
            active_app_group: "none".to_string(),
            circadian_band: "afternoon".to_string(),
            digital_absent: true,
            hr_mean: 70.0,
            steps_count: 0,
            state_signature: "cluster-phys-0000|none|cytology_lab|true|afternoon".to_string(),
            correlated_candidates: vec![PatternMatchCandidate {
                label: "study.pathology".to_string(),
                score: 0.74,
                cluster_pmi_score: 0.9,
                p_label_given_cluster: 0.85,
                support_count: 4,
                evidence: vec!["cluster:cluster-phys-0000".to_string()],
            }],
            cooccurrence_pairs: 4,
        }
    }

    fn dummy_features() -> FeatureVector {
        FeatureVector {
            accel_mag_mean: 9.81,
            accel_mag_std: 0.08,
            accel_mag_max: 9.95,
            accel_mag_zcr: 0.2,
            gyro_mag_mean: 0.09,
            gyro_mag_std: 0.02,
            hr_mean: 70.0,
            hr_std: 1.0,
            steps_count: 0,
            worn_ratio: 1.0,
            screen_on_ratio: 0.0,
            digital_absent: true,
        }
    }

    #[test]
    fn external_system_one_response_respects_wrong_label_feedback() {
        let snap = dummy_snapshot();
        let feat = dummy_features();
        let ctx = ContextSignals {
            location_zone: Some("cytology_lab".to_string()),
            active_app: None,
            is_night: false,
            nearby_tools: Vec::new(),
            motion_hint: Some(MotionPattern::FineManualWork),
        };

        let ext = SystemOneDecisionResponse {
            choice: "clinical.microscopy".to_string(),
            confidence: 0.92,
            scores: vec![],
            model_version: Some("laya-421m-int8".to_string()),
            evidence: vec!["state:lab_posture".to_string()],
        };

        let scorer = DecisionScorer::default();
        let rejected = HashSet::new();
        let accepted = score_decision_candidates(&snap, &feat, &ctx, Some(&ext), &scorer, &rejected);
        assert_eq!(accepted.label, "clinical.microscopy");
        assert_eq!(accepted.band, InferenceBand::Assert);
        assert_eq!(accepted.model_version, "laya-421m-int8");
        assert!(accepted.evidence.iter().any(|e| e == "cluster:cluster-phys-0000"));

        // Negative feedback for clinical.microscopy knocks it down or falls back to study.pathology.
        let mut penalized_scorer = DecisionScorer::default();
        penalized_scorer.record_feedback(&FeedbackRecord::wrong_label(
            "clinical.microscopy",
            "cytology_lab",
            None,
            vec![],
        ));
        let mut rej = HashSet::new();
        rej.insert("clinical.microscopy".to_string());
        let fallback = score_decision_candidates(&snap, &feat, &ctx, Some(&ext), &penalized_scorer, &rej);
        assert_eq!(fallback.label, "study.pathology");
        assert_eq!(fallback.band, InferenceBand::Propose);
    }

    #[test]
    fn request_packet_serializes_choices_and_priors_compactly() {
        let snap = dummy_snapshot();
        let req = build_system_one_request(
            Some("laya-421m".to_string()),
            &snap,
            Some("coding"),
            vec![SystemOneChoiceOption {
                label: "study.pathology".to_string(),
                context_group: Some("study".to_string()),
            }],
            &HashSet::new(),
        );
        let json = serde_json::to_string(&req).expect("serialize");
        assert!(json.contains("cluster-phys-0000"));
        assert!(json.contains("study.pathology"));
    }
}
