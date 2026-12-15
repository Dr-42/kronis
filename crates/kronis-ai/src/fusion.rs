use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::features::FeatureVector;

const DEFAULT_FUSION_RULES_JSON: &str = include_str!("../presets/default_fusion_rules.json");
const FUSION_RULES_FILE: &str = "fusion_rules.json";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MotionPattern {
    FineManualWork,
    ReadingPosture,
    TypingLike,
    HighExertion,
    Walking,
    Still,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ContextSignals {
    #[serde(default)]
    pub location_zone: Option<String>,
    #[serde(default)]
    pub active_app: Option<String>,
    #[serde(default)]
    pub is_night: bool,
    #[serde(default)]
    pub nearby_tools: Vec<String>,
    #[serde(default)]
    pub motion_hint: Option<MotionPattern>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FusionCandidate {
    pub label: String,
    pub confidence: f32,
    pub evidence: Vec<String>,
    pub rule_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FusionRule {
    pub id: String,
    pub label: String,
    pub confidence: f32,
    #[serde(default)]
    pub motion: Vec<MotionPattern>,
    #[serde(default)]
    pub app_contains: Vec<String>,
    #[serde(default)]
    pub app_excludes: Vec<String>,
    #[serde(default)]
    pub zone_contains: Vec<String>,
    #[serde(default)]
    pub tool_contains: Vec<String>,
    #[serde(default)]
    pub digital_absent: Option<bool>,
    #[serde(default)]
    pub is_night: Option<bool>,
    #[serde(default)]
    pub hr_min: Option<f64>,
    #[serde(default)]
    pub hr_max: Option<f64>,
    #[serde(default)]
    pub accel_std_min: Option<f64>,
    #[serde(default)]
    pub accel_std_max: Option<f64>,
    #[serde(default)]
    pub fallback_only: bool,
    #[serde(default)]
    pub evidence: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FusionRuleSet {
    #[serde(default = "default_rule_version")]
    pub version: u32,
    #[serde(default)]
    pub rules: Vec<FusionRule>,
}

fn default_rule_version() -> u32 {
    1
}

pub fn load_fusion_rules_from_str(raw: &str) -> std::result::Result<FusionRuleSet, serde_json::Error> {
    serde_json::from_str(raw)
}

pub fn default_fusion_rules() -> FusionRuleSet {
    load_fusion_rules_from_str(DEFAULT_FUSION_RULES_JSON)
        .expect("embedded default_fusion_rules.json must be valid JSON")
}

pub fn load_fusion_rules_from_dir(data_dir: &Path) -> FusionRuleSet {
    let path = data_dir.join(FUSION_RULES_FILE);
    if let Ok(raw) = std::fs::read_to_string(path)
        && let Ok(ruleset) = load_fusion_rules_from_str(&raw)
    {
        return ruleset;
    }
    default_fusion_rules()
}

pub fn save_fusion_rules_to_dir(data_dir: &Path, ruleset: &FusionRuleSet) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let path = data_dir.join(FUSION_RULES_FILE);
    let tmp = data_dir.join(format!(".{FUSION_RULES_FILE}.tmp.{}", std::process::id()));
    let json = serde_json::to_string_pretty(ruleset).unwrap_or_else(|_| "{}".to_string());
    std::fs::write(&tmp, json)?;
    std::fs::rename(tmp, path)
}

pub fn infer_motion_pattern(f: &FeatureVector) -> MotionPattern {
    if f.accel_mag_std >= 1.5 || f.hr_mean >= 115.0 {
        return MotionPattern::HighExertion;
    }
    if f.steps_count >= 3 || f.accel_mag_std >= 0.7 {
        return MotionPattern::Walking;
    }
    if !f.digital_absent && f.gyro_mag_mean >= 0.08 && f.accel_mag_std >= 0.08 {
        return MotionPattern::TypingLike;
    }
    if f.gyro_mag_mean >= 0.05 && f.accel_mag_std >= 0.03 && f.accel_mag_std < 0.45 {
        return MotionPattern::FineManualWork;
    }
    if f.accel_mag_std < 0.12 && f.gyro_mag_mean < 0.08 && f.worn_ratio >= 0.5 {
        return MotionPattern::ReadingPosture;
    }
    MotionPattern::Still
}

fn any_substring_match(haystack: Option<&str>, needles: &[String]) -> Option<String> {
    let h = haystack?.trim();
    if h.is_empty() {
        return None;
    }
    let lower = h.to_ascii_lowercase();
    for needle in needles {
        let nl = needle.trim().to_ascii_lowercase();
        if !nl.is_empty() && lower.contains(&nl) {
            return Some(h.to_string());
        }
    }
    None
}

fn eval_rule(
    rule: &FusionRule,
    pattern: MotionPattern,
    features: &FeatureVector,
    ctx: &ContextSignals,
) -> Option<FusionCandidate> {
    if !rule.motion.is_empty() && !rule.motion.contains(&pattern) {
        return None;
    }
    if let Some(want_absent) = rule.digital_absent
        && features.digital_absent != want_absent
    {
        return None;
    }
    if let Some(want_night) = rule.is_night
        && ctx.is_night != want_night
    {
        return None;
    }
    if let Some(hr_min) = rule.hr_min
        && features.hr_mean < hr_min
    {
        return None;
    }
    if let Some(hr_max) = rule.hr_max
        && (features.hr_mean <= 0.0 || features.hr_mean >= hr_max)
    {
        return None;
    }
    if let Some(amin) = rule.accel_std_min
        && features.accel_mag_std < amin
    {
        return None;
    }
    if let Some(amax) = rule.accel_std_max
        && features.accel_mag_std >= amax
    {
        return None;
    }
    if !rule.app_excludes.is_empty()
        && any_substring_match(ctx.active_app.as_deref(), &rule.app_excludes).is_some()
    {
        return None;
    }

    let mut evidence = rule.evidence.clone();
    if !rule.app_contains.is_empty() {
        let matched = any_substring_match(ctx.active_app.as_deref(), &rule.app_contains)?;
        let tag = format!("app:{matched}");
        if !evidence.contains(&tag) {
            evidence.push(tag);
        }
    }
    if !rule.zone_contains.is_empty() {
        let matched = any_substring_match(ctx.location_zone.as_deref(), &rule.zone_contains)?;
        let tag = format!("zone:{matched}");
        if !evidence.contains(&tag) {
            evidence.push(tag);
        }
    }
    if !rule.tool_contains.is_empty() {
        let matched = ctx
            .nearby_tools
            .iter()
            .find(|t| any_substring_match(Some(t.as_str()), &rule.tool_contains).is_some())?;
        let tag = format!("tool:{matched}");
        if !evidence.contains(&tag) {
            evidence.push(tag);
        }
    }

    let motion_tag = format!("motion:{pattern:?}").to_ascii_lowercase();
    if !evidence.contains(&motion_tag) {
        evidence.push(motion_tag);
    }
    if features.digital_absent && !evidence.iter().any(|e| e == "digital:absent") {
        evidence.push("digital:absent".to_string());
    }
    if ctx.is_night && !evidence.iter().any(|e| e == "circadian:night") {
        evidence.push("circadian:night".to_string());
    }
    if !features.digital_absent {
        let scr_tag = format!("screen_on:{:.2}", features.screen_on_ratio);
        if !evidence.iter().any(|e| e.starts_with("screen_on:")) {
            evidence.push(scr_tag);
        }
    }

    Some(FusionCandidate {
        label: rule.label.clone(),
        confidence: rule.confidence.clamp(0.0, 0.99),
        evidence,
        rule_id: rule.id.clone(),
    })
}

/// Evaluates JSON-driven contextual fusion rules into ranked activity candidates.
/// Every returned candidate carries non-empty `evidence`, treating `digital_absent`
/// as a first-class signal.
pub fn fuse_evidence_with_rules(
    features: &FeatureVector,
    ctx: &ContextSignals,
    ruleset: &FusionRuleSet,
) -> Vec<FusionCandidate> {
    let pattern = ctx
        .motion_hint
        .unwrap_or_else(|| infer_motion_pattern(features));
    let mut primary = Vec::new();
    let mut fallback = Vec::new();

    for rule in &ruleset.rules {
        if let Some(cand) = eval_rule(rule, pattern, features, ctx) {
            if rule.fallback_only {
                fallback.push(cand);
            } else {
                primary.push(cand);
            }
        }
    }

    let mut candidates = if !primary.is_empty() {
        primary
    } else {
        fallback
    };

    if candidates.is_empty() {
        let mut evidence = vec![format!("motion:{pattern:?}").to_ascii_lowercase()];
        if features.digital_absent {
            evidence.push("digital:absent".to_string());
        } else {
            evidence.push("digital:present".to_string());
        }
        if let Some(z) = &ctx.location_zone {
            evidence.push(format!("zone:{z}"));
        }
        candidates.push(FusionCandidate {
            label: "unknown".to_string(),
            confidence: 0.12,
            evidence,
            rule_id: "rule.fallback.unknown".to_string(),
        });
    }

    candidates.sort_by(|a, b| {
        b.confidence
            .partial_cmp(&a.confidence)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.label.cmp(&b.label))
    });
    candidates
}

pub fn fuse_evidence(features: &FeatureVector, ctx: &ContextSignals) -> Vec<FusionCandidate> {
    fuse_evidence_with_rules(features, ctx, &default_fusion_rules())
}

pub fn fuse_top(features: &FeatureVector, ctx: &ContextSignals) -> FusionCandidate {
    let mut list = fuse_evidence(features, ctx);
    if list.is_empty() {
        FusionCandidate {
            label: "unknown".to_string(),
            confidence: 0.0,
            evidence: vec!["fallback:no_signal".to_string()],
            rule_id: "rule.fallback.empty".to_string(),
        }
    } else {
        list.remove(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_features() -> FeatureVector {
        FeatureVector {
            accel_mag_mean: 9.81,
            accel_mag_std: 0.08,
            accel_mag_max: 10.0,
            accel_mag_zcr: 0.1,
            gyro_mag_mean: 0.09,
            gyro_mag_std: 0.02,
            hr_mean: 68.0,
            hr_std: 1.2,
            steps_count: 0,
            worn_ratio: 1.0,
            screen_on_ratio: 0.0,
            digital_absent: true,
        }
    }

    #[test]
    fn custom_json_rules_drive_domain_specific_fusion_cleanly() {
        let pack_rules = load_fusion_rules_from_str(
            r#"{
              "version": 1,
              "rules": [
                {
                  "id": "rule.pack.microscopy",
                  "label": "clinical.microscopy",
                  "confidence": 0.94,
                  "motion": ["fine_manual_work"],
                  "zone_contains": ["cytology_lab"],
                  "tool_contains": ["microscope"],
                  "digital_absent": true
                },
                {
                  "id": "rule.pack.reading.couch",
                  "label": "reading.physical",
                  "confidence": 0.91,
                  "motion": ["reading_posture"],
                  "zone_contains": ["couch"],
                  "digital_absent": true,
                  "is_night": true
                }
              ]
            }"#,
        )
        .expect("parse custom rules");

        let micro_ctx = ContextSignals {
            location_zone: Some("cytology_lab".to_string()),
            active_app: None,
            is_night: false,
            nearby_tools: vec!["microscope".to_string()],
            motion_hint: Some(MotionPattern::FineManualWork),
        };
        let top_micro = fuse_evidence_with_rules(&base_features(), &micro_ctx, &pack_rules)
            .into_iter()
            .next()
            .unwrap();
        assert_eq!(top_micro.label, "clinical.microscopy");
        assert!(top_micro.confidence >= 0.90);
        assert!(top_micro.evidence.iter().any(|e| e == "digital:absent"));
        assert!(top_micro.evidence.iter().any(|e| e == "tool:microscope"));

        let read_ctx = ContextSignals {
            location_zone: Some("living_couch".to_string()),
            active_app: None,
            is_night: true,
            nearby_tools: vec![],
            motion_hint: Some(MotionPattern::ReadingPosture),
        };
        let top_read = fuse_evidence_with_rules(&base_features(), &read_ctx, &pack_rules)
            .into_iter()
            .next()
            .unwrap();
        assert_eq!(top_read.label, "reading.physical");
        assert!(top_read.evidence.iter().any(|e| e == "digital:absent"));
        assert!(top_read.evidence.iter().any(|e| e == "circadian:night"));
    }

    #[test]
    fn default_json_rules_fuse_workout_reading_and_coding() {
        let mut workout_f = base_features();
        workout_f.accel_mag_std = 2.8;
        workout_f.hr_mean = 148.0;
        let workout_ctx = ContextSignals {
            location_zone: Some("gym".to_string()),
            ..Default::default()
        };
        assert_eq!(fuse_top(&workout_f, &workout_ctx).label, "workout");

        let mut coding_f = base_features();
        coding_f.accel_mag_std = 0.14;
        coding_f.gyro_mag_mean = 0.12;
        coding_f.screen_on_ratio = 1.0;
        coding_f.digital_absent = false;
        let coding_ctx = ContextSignals {
            active_app: Some("vscode".to_string()),
            ..Default::default()
        };
        assert_eq!(fuse_top(&coding_f, &coding_ctx).label, "coding");

        let reading_ctx = ContextSignals {
            active_app: Some("okular".to_string()),
            ..Default::default()
        };
        assert_eq!(fuse_top(&coding_f, &reading_ctx).label, "reading");
    }
}
