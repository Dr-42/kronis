use std::collections::HashMap;

use kronis_core::types::{new_uuid_v7, now_ms};
use kronis_core::{InferenceBand, InferencePayload, KronisDb, MicroLabelPayload, Node};
use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::fusion::FusionCandidate;

pub const SUPPRESS_THRESHOLD: f32 = 0.20;
pub const ASSERT_THRESHOLD: f32 = 0.90;

/// Maps calibrated confidence in `[0.0, 1.0]` to the 3-band decision policy:
/// - `Suppress < 0.20`
/// - `0.20 <= Propose < 0.90`
/// - `Assert >= 0.90`
pub fn classify_band(confidence: f32) -> InferenceBand {
    let c = if confidence.is_nan() {
        0.0
    } else {
        confidence.clamp(0.0, 1.0)
    };
    if c < SUPPRESS_THRESHOLD {
        InferenceBand::Suppress
    } else if c < ASSERT_THRESHOLD {
        InferenceBand::Propose
    } else {
        InferenceBand::Assert
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FeedbackRecord {
    pub id: String,
    pub predicted_label: String,
    #[serde(default)]
    pub corrected_label: Option<String>,
    pub is_wrong_label: bool,
    pub context_tag: String,
    #[serde(default)]
    pub evidence: Vec<String>,
    pub ts_ms: i64,
}

impl FeedbackRecord {
    pub fn wrong_label(
        predicted_label: impl Into<String>,
        context_tag: impl Into<String>,
        corrected_label: Option<String>,
        evidence: Vec<String>,
    ) -> Self {
        Self {
            id: new_uuid_v7(),
            predicted_label: predicted_label.into(),
            corrected_label,
            is_wrong_label: true,
            context_tag: context_tag.into(),
            evidence,
            ts_ms: now_ms(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DecisionScorer {
    pub model_version: String,
    pub penalty_step: f32,
    pub wrong_label_counts: HashMap<(String, String), u32>,
}

impl Default for DecisionScorer {
    fn default() -> Self {
        Self::new("kronis-fusion-v1")
    }
}

impl DecisionScorer {
    pub fn new(model_version: impl Into<String>) -> Self {
        Self {
            model_version: model_version.into(),
            penalty_step: 0.35,
            wrong_label_counts: HashMap::new(),
        }
    }

    pub fn record_feedback(&mut self, feedback: &FeedbackRecord) {
        let is_negative = feedback.is_wrong_label
            || feedback
                .corrected_label
                .as_deref()
                .map(|s| s.eq_ignore_ascii_case("wrong label"))
                .unwrap_or(false);
        if is_negative {
            let key = (
                feedback.predicted_label.trim().to_ascii_lowercase(),
                feedback.context_tag.trim().to_ascii_lowercase(),
            );
            *self.wrong_label_counts.entry(key).or_insert(0) += 1;
        }
    }

    pub fn score_candidate(&self, candidate: &FusionCandidate, context_tag: &str) -> InferencePayload {
        let lbl = candidate.label.trim().to_ascii_lowercase();
        let ctx = context_tag.trim().to_ascii_lowercase();
        let mut count = self
            .wrong_label_counts
            .get(&(lbl.clone(), ctx.clone()))
            .copied()
            .unwrap_or(0);
        for global_ctx in ["inference_review", "watch", "wrong_label"] {
            if ctx != global_ctx {
                count = count.saturating_add(
                    self.wrong_label_counts
                        .get(&(lbl.clone(), global_ctx.to_string()))
                        .copied()
                        .unwrap_or(0),
                );
            }
        }
        let penalty = if count >= 2 {
            1.0
        } else {
            (count as f32) * self.penalty_step
        };
        let calibrated = (candidate.confidence - penalty).clamp(0.0, 1.0);
        let band = classify_band(calibrated);
        let mut evidence = if candidate.evidence.is_empty() {
            vec!["evidence:unspecified".to_string()]
        } else {
            candidate.evidence.clone()
        };
        if count > 0 {
            evidence.push(format!("negative_feedback:wrong_label_x{count}"));
        }

        InferencePayload {
            label: candidate.label.clone(),
            confidence: calibrated,
            evidence,
            band,
            model_version: self.model_version.clone(),
        }
    }
}

/// Persists a `FeedbackRecord` (including `Wrong label` negative samples) as a
/// `MicroLabel` node in `KronisDb` for offline calibration and CRDT sync.
pub fn persist_feedback_to_db(
    db: &KronisDb,
    owner: &str,
    space: &str,
    target_node_id: Option<String>,
    feedback: &FeedbackRecord,
) -> Result<String> {
    let label_str = if feedback.is_wrong_label {
        feedback
            .corrected_label
            .clone()
            .unwrap_or_else(|| "Wrong label".to_string())
    } else {
        feedback
            .corrected_label
            .clone()
            .unwrap_or_else(|| feedback.predicted_label.clone())
    };
    let payload = MicroLabelPayload {
        label: label_str,
        context: feedback.context_tag.clone(),
        target_node_id,
        is_negative: feedback.is_wrong_label,
        ts_ms: feedback.ts_ms,
    };
    let id = feedback.id.clone();
    let node = Node {
        id: id.clone(),
        kind: "MicroLabel".to_string(),
        space: space.to_string(),
        owner: owner.to_string(),
        created_at: feedback.ts_ms,
        updated_at: feedback.ts_ms,
        deleted: false,
        payload: serde_json::to_value(payload)?,
    };
    db.upsert_node(&node)?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_three_calibrated_bands() {
        assert_eq!(classify_band(0.0), InferenceBand::Suppress);
        assert_eq!(classify_band(0.19), InferenceBand::Suppress);
        assert_eq!(classify_band(0.20), InferenceBand::Propose);
        assert_eq!(classify_band(0.89), InferenceBand::Propose);
        assert_eq!(classify_band(0.90), InferenceBand::Assert);
        assert_eq!(classify_band(1.0), InferenceBand::Assert);
    }

    #[test]
    fn wrong_label_negative_feedback_penalizes_confidence_and_persists() {
        let mut scorer = DecisionScorer::default();
        let candidate = FusionCandidate {
            label: "clinical.microscopy".to_string(),
            confidence: 0.94,
            evidence: vec!["motion:fine_manual_work".into(), "digital:absent".into()],
            rule_id: "rule.microscopy.cytology".into(),
        };

        let initial = scorer.score_candidate(&candidate, "cytology_lab");
        assert_eq!(initial.band, InferenceBand::Assert);

        let fb = FeedbackRecord::wrong_label(
            "clinical.microscopy",
            "cytology_lab",
            Some("Wrong label".into()),
            vec!["user:tap".into()],
        );
        scorer.record_feedback(&fb);

        let after_one = scorer.score_candidate(&candidate, "cytology_lab");
        assert_eq!(after_one.band, InferenceBand::Propose);
        assert!((after_one.confidence - 0.59).abs() < 1e-5);

        let db = KronisDb::open_in_memory().expect("open db");
        let node_id = persist_feedback_to_db(&db, "dr42", "private", None, &fb).expect("persist");
        let stored = db.get_node(&node_id).expect("get").expect("exists");
        assert_eq!(stored.kind, "MicroLabel");
        assert_eq!(stored.payload["is_negative"], true);
        let mut scorer_global = DecisionScorer::default();
        scorer_global.record_feedback(&FeedbackRecord::wrong_label(
            "Cores",
            "inference_review",
            Some("Wrong label".into()),
            vec![],
        ));
        let cores_cand = FusionCandidate {
            label: "Cores".to_string(),
            confidence: 0.62,
            evidence: vec!["laya".into()],
            rule_id: "laya".into(),
        };
        // Rejection under "inference_review" must penalize candidates scored under zone "home".
        let penalized_home = scorer_global.score_candidate(&cores_cand, "home");
        assert!((penalized_home.confidence - 0.27).abs() < 1e-5);
    }
}
