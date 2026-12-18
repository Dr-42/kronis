use std::collections::{HashMap, HashSet};

use kronis_core::{
    ActivityTypePayload, InferenceBand, InferencePayload, KronisDb, MicroLabelPayload,
    TimeBlockPayload,
};
use serde::{Deserialize, Serialize};

use crate::fusion::{
    default_fusion_rules, fuse_evidence_with_rules, ContextSignals, FusionCandidate, FusionRuleSet,
    MotionPattern,
};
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
    #[serde(default)]
    pub active_block_duration_min: Option<u64>,
    #[serde(default)]
    pub concrete_signals: Vec<String>,
    pub pattern_priors: Vec<PatternPriorDto>,
    pub recent_rejections: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SystemOneChoiceOption {
    pub label: String,
    #[serde(default)]
    pub context_group: Option<String>,
    #[serde(default)]
    pub usage_count: usize,
    #[serde(default)]
    pub recent_titles: Vec<String>,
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

    let mut usage_by_label: HashMap<String, (usize, i64, Vec<String>)> = HashMap::new();
    if let Ok(blocks) = db.list_nodes_by_kind("TimeBlock", space) {
        let mut parsed: Vec<(i64, TimeBlockPayload)> = blocks
            .into_iter()
            .filter_map(|n| {
                serde_json::from_value::<TimeBlockPayload>(n.payload)
                    .ok()
                    .filter(|tb| !matches!(tb.source.as_str(), "seed" | "demo"))
                    .map(|tb| (tb.start_ms, tb))
            })
            .collect();
        parsed.sort_by_key(|b| std::cmp::Reverse(b.0));
        for (_, tb) in parsed {
            let key = tb.activity_type.trim().to_ascii_lowercase();
            let entry = usage_by_label
                .entry(key)
                .or_insert_with(|| (0, 0, Vec::new()));
            entry.0 += 1;
            entry.1 = entry.1.max(tb.start_ms);
            let title = tb.title.trim();
            if !title.is_empty()
                && !title.eq_ignore_ascii_case(&tb.activity_type)
                && !entry.2.iter().any(|t| t.eq_ignore_ascii_case(title))
                && entry.2.len() < 3
            {
                entry.2.push(title.to_string());
            }
        }
    }

    let mut rejected_counts: HashMap<String, usize> = HashMap::new();
    if let Ok(labels) = db.list_nodes_by_kind("MicroLabel", space) {
        for n in labels {
            if let Ok(ml) = serde_json::from_value::<MicroLabelPayload>(n.payload)
                && ml.is_negative
                && !ml.label.eq_ignore_ascii_case("wrong label")
            {
                *rejected_counts
                    .entry(ml.label.trim().to_ascii_lowercase())
                    .or_insert(0) += 1;
            }
        }
    }

    let mut out: Vec<(usize, i64, SystemOneChoiceOption)> = Vec::new();
    let mut seen = HashSet::new();
    for n in nodes {
        if let Ok(at) = serde_json::from_value::<ActivityTypePayload>(n.payload) {
            let trimmed = at.name.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("unknown") {
                continue;
            }
            let lower = trimmed.to_ascii_lowercase();
            if !seen.insert(lower.clone()) {
                continue;
            }
            let (usage_count, last_used, recent_titles) = usage_by_label
                .get(&lower)
                .cloned()
                .unwrap_or((0, 0, Vec::new()));
            let rej = rejected_counts.get(&lower).copied().unwrap_or(0);
            // Exclude never-used typo/phantom types that the user has already rejected.
            if usage_count == 0 && rej > 0 {
                continue;
            }
            out.push((
                usage_count,
                last_used,
                SystemOneChoiceOption {
                    label: trimmed.to_string(),
                    context_group: at.context_group,
                    usage_count,
                    recent_titles,
                },
            ));
        }
    }
    out.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.label.cmp(&b.2.label))
    });
    out.into_iter().map(|(_, _, opt)| opt).collect()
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
    // Only forward genuinely discriminative pattern priors into System-1 so catch-all clusters
    // never bias Laya away from concrete active_app / sensor evidence.
    let strong_priors = snapshot
        .correlated_candidates
        .iter()
        .filter(|c| c.score >= 0.48 && (c.cluster_pmi_score > 0.12 || c.support_count >= 3))
        .map(|c| PatternPriorDto {
            label: c.label.clone(),
            prior_score: c.score,
            support_count: c.support_count,
        })
        .collect();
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
            active_block_duration_min: None,
            concrete_signals: Vec::new(),
            pattern_priors: strong_priors,
            recent_rejections: rej,
        },
        choices,
    }
}

pub fn score_decision_candidates(
    snapshot: &PatternSnapshot,
    features: &crate::features::FeatureVector,
    ctx: &ContextSignals,
    external_response: Option<&SystemOneDecisionResponse>,
    scorer: &DecisionScorer,
    recently_rejected: &HashSet<String>,
) -> InferencePayload {
    score_decision_candidates_with_rules(
        snapshot,
        features,
        ctx,
        &default_fusion_rules(),
        external_response,
        scorer,
        recently_rejected,
    )
}

pub fn score_decision_candidates_with_rules(
    snapshot: &PatternSnapshot,
    features: &crate::features::FeatureVector,
    ctx: &ContextSignals,
    fusion_rules: &FusionRuleSet,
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

    // 2. Merge JSON-driven context rules so cold-start works before habit samples accumulate.
    for rule_cand in fuse_evidence_with_rules(features, ctx, fusion_rules) {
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
        let ext_stay = ext.evidence.iter().any(|e| e == "laya:stay");
        if ext_stay && (ext.choice.trim().is_empty() || ext.choice.eq_ignore_ascii_case("unknown")) {
            // Laya chose `continue_current` (no new shift). Keep only strong concrete foreground signals
            // (e.g., active IDE/game/PDF) and suppress speculative cluster/habit guesses.
            merged.retain(|_, cand| {
                cand.confidence >= 0.78
                    && cand.evidence.iter().any(|e| {
                        e.starts_with("app:")
                            || e.starts_with("tool:")
                            || e.starts_with("motion:high")
                    })
            });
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
                    // Preserve strong concrete foreground signals (IDE, PDF, workout, microscopy)
                    // and reward agreement between Laya + Stage-1/Rules instead of suppressing them.
                    let concrete_rule = existing.confidence >= 0.62
                        && existing.evidence.iter().any(|e| {
                            e.starts_with("app:")
                                || e.starts_with("tool:")
                                || e.starts_with("motion:high")
                                || e.starts_with("motion:walking")
                        });
                    let blended = (prob * 0.68 + existing.confidence * 0.32).clamp(0.0, 0.99);
                    existing.confidence = if concrete_rule {
                        if prob >= 0.35 {
                            (existing.confidence.max(prob) + 0.04).min(0.97)
                        } else {
                            blended.max(existing.confidence * 0.88)
                        }
                    } else if prob >= 0.35 && existing.confidence >= 0.35 {
                        (blended + 0.05).clamp(existing.confidence * 0.90, 0.97)
                    } else {
                        blended
                    };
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
                usage_count: 3,
                recent_titles: vec!["Robbins Slides".to_string()],
            }],
            &HashSet::new(),
        );
        let json = serde_json::to_string(&req).expect("serialize");
        assert!(json.contains("cluster-phys-0000"));
        assert!(json.contains("study.pathology"));
    }

    #[test]
    fn load_choice_options_drops_rejected_unused_typos_and_ranks_by_usage() {
        let db = KronisDb::open_in_memory().expect("db");
        db.seed_day_one("dr42", "private").expect("seed");
        // Add custom "Chores" and an unused typo "Cores"
        let chores = kronis_core::Node {
            id: "acttype:custom:chores".to_string(),
            kind: "ActivityType".to_string(),
            space: "private".to_string(),
            owner: "dr42".to_string(),
            created_at: 900,
            updated_at: 900,
            deleted: false,
            payload: serde_json::json!({
                "name": "Chores",
                "parent": null,
                "color_hex": "#22c55e",
                "context_group": "home"
            }),
        };
        db.upsert_node(&chores).expect("upsert chores");
        let typo = kronis_core::Node {
            id: "acttype:typo:cores".to_string(),
            kind: "ActivityType".to_string(),
            space: "private".to_string(),
            owner: "dr42".to_string(),
            created_at: 1000,
            updated_at: 1000,
            deleted: false,
            payload: serde_json::json!({
                "name": "Cores",
                "parent": null,
                "color_hex": "#00ff00",
                "context_group": "home"
            }),
        };
        db.upsert_node(&typo).expect("upsert typo");
        let rej = kronis_core::Node {
            id: "ml:inf:rej-cores".to_string(),
            kind: "MicroLabel".to_string(),
            space: "private".to_string(),
            owner: "dr42".to_string(),
            created_at: 2000,
            updated_at: 2000,
            deleted: false,
            payload: serde_json::to_value(MicroLabelPayload {
                label: "Cores".to_string(),
                context: "inference_review".to_string(),
                target_node_id: Some("inf-cores".to_string()),
                is_negative: true,
                ts_ms: 2000,
            })
            .expect("json"),
        };
        db.upsert_node(&rej).expect("upsert rej");
        db.start_or_switch_timeblock("dr42", "private", 3000, "Chores", "Upppp", "manual", vec![])
            .expect("chores");

        let opts = load_choice_options(&db, "private");
        assert!(!opts.iter().any(|o| o.label == "Cores"));
        assert_eq!(opts[0].label, "Chores");
        assert_eq!(opts[0].usage_count, 1);
    }

    #[test]
    fn laya_stay_response_suppresses_weak_guessing() {
        let snap = dummy_snapshot();
        let mut feat = dummy_features();
        feat.digital_absent = true;
        let ctx = ContextSignals {
            location_zone: Some("home".to_string()),
            active_app: None,
            is_night: false,
            nearby_tools: Vec::new(),
            motion_hint: Some(MotionPattern::Still),
        };
        let ext = SystemOneDecisionResponse {
            choice: "unknown".to_string(),
            confidence: 0.0,
            scores: vec![],
            model_version: Some("laya-onnx".to_string()),
            evidence: vec!["laya:stay".to_string()],
        };
        let out = score_decision_candidates(&snap, &feat, &ctx, Some(&ext), &DecisionScorer::default(), &HashSet::new());
        assert_eq!(out.band, InferenceBand::Suppress);
    }
}
