use serde::{Deserialize, Serialize};

use crate::features::FeatureVector;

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

fn zone_matches(zone: Option<&str>, needle: &str) -> bool {
    zone.map(|z| z.to_ascii_lowercase().contains(needle))
        .unwrap_or(false)
}

fn is_ide_app(app: Option<&str>) -> bool {
    let Some(a) = app else {
        return false;
    };
    let lower = a.to_ascii_lowercase();
    if lower.contains("reader") || lower.contains("browser") || lower.contains("gaming") || lower.contains("anki") {
        return false;
    }
    ["code", "vscode", "neovim", "nvim", "vim", "rustrover", "zed", "emacs", "helix", "antigravity"]
        .iter()
        .any(|k| lower.contains(k))
}

fn app_matches(app: Option<&str>, keywords: &[&str]) -> bool {
    let Some(a) = app else {
        return false;
    };
    let lower = a.to_ascii_lowercase();
    keywords.iter().any(|k| lower.contains(k))
}

fn has_tool(tools: &[String], needle: &str) -> bool {
    tools
        .iter()
        .any(|t| t.to_ascii_lowercase().contains(needle))
}

/// Fuses motion features and contextual channels into ranked activity candidates.
/// Every returned candidate is guaranteed to carry a non-empty `evidence` vector,
/// treating absence of digital activity (`digital_absent`) as a first-class signal.
pub fn fuse_evidence(features: &FeatureVector, ctx: &ContextSignals) -> Vec<FusionCandidate> {
    let pattern = ctx
        .motion_hint
        .unwrap_or_else(|| infer_motion_pattern(features));
    let mut candidates = Vec::new();

    // 1. fine_manual_work + cytology_lab + digital_absent -> clinical.microscopy
    if pattern == MotionPattern::FineManualWork
        && zone_matches(ctx.location_zone.as_deref(), "cytology_lab")
        && features.digital_absent
    {
        let mut evidence = vec![
            "motion:fine_manual_work".to_string(),
            "zone:cytology_lab".to_string(),
            "digital:absent".to_string(),
        ];
        if has_tool(&ctx.nearby_tools, "microscope") {
            evidence.push("tool:microscope".to_string());
        }
        candidates.push(FusionCandidate {
            label: "clinical.microscopy".to_string(),
            confidence: 0.94,
            evidence,
            rule_id: "rule.microscopy.cytology".to_string(),
        });
    }

    // 2. reading_posture + home_couch + digital_absent + night -> reading.physical
    if pattern == MotionPattern::ReadingPosture
        && zone_matches(ctx.location_zone.as_deref(), "home_couch")
        && features.digital_absent
        && ctx.is_night
    {
        candidates.push(FusionCandidate {
            label: "reading.physical".to_string(),
            confidence: 0.91,
            evidence: vec![
                "motion:reading_posture".to_string(),
                "zone:home_couch".to_string(),
                "digital:absent".to_string(),
                "circadian:night".to_string(),
            ],
            rule_id: "rule.reading.physical.night".to_string(),
        });
    }

    // 3. high motion + high HR + gym -> workout
    let high_motion =
        pattern == MotionPattern::HighExertion || features.accel_mag_std >= 1.2;
    let high_hr = features.hr_mean >= 110.0;
    if high_motion && high_hr && zone_matches(ctx.location_zone.as_deref(), "gym") {
        let mut evidence = vec![
            format!("motion:high(std={:.2})", features.accel_mag_std),
            format!("hr:elevated({:.0}bpm)", features.hr_mean),
            "zone:gym".to_string(),
        ];
        if features.digital_absent {
            evidence.push("digital:absent".to_string());
        }
        candidates.push(FusionCandidate {
            label: "workout".to_string(),
            confidence: 0.95,
            evidence,
            rule_id: "rule.workout.gym".to_string(),
        });
    }

    // 4. typing_like or active IDE focus -> coding
    if is_ide_app(ctx.active_app.as_deref()) && !features.digital_absent {
        let app_name = ctx.active_app.as_deref().unwrap_or("ide");
        let (conf, motion_tag) = if pattern == MotionPattern::TypingLike {
            (0.91, "motion:typing_like".to_string())
        } else {
            (0.78, format!("motion:{pattern:?}").to_ascii_lowercase())
        };
        candidates.push(FusionCandidate {
            label: "coding".to_string(),
            confidence: conf,
            evidence: vec![
                motion_tag,
                format!("app:{app_name}"),
                format!("screen_on:{:.2}", features.screen_on_ratio),
            ],
            rule_id: "rule.coding.ide".to_string(),
        });
    }

    // 4b. Anki active -> study.anki
    if !features.digital_absent && app_matches(ctx.active_app.as_deref(), &["anki"]) {
        candidates.push(FusionCandidate {
            label: "study.anki".to_string(),
            confidence: 0.90,
            evidence: vec![
                "app:anki".to_string(),
                format!("motion:{pattern:?}").to_ascii_lowercase(),
            ],
            rule_id: "rule.study.anki".to_string(),
        });
    }

    // 4c. PDF / Pathology reader -> study.pdf or study.pathology
    if !features.digital_absent
        && app_matches(ctx.active_app.as_deref(), &["pdf_reader", "study_reader", "okular", "zathura", "evince"])
    {
        let label = if app_matches(ctx.active_app.as_deref(), &["pathology", "hist", "cytol"]) {
            "study.pathology"
        } else {
            "study.pdf"
        };
        candidates.push(FusionCandidate {
            label: label.to_string(),
            confidence: 0.84,
            evidence: vec![
                format!("app:{}", ctx.active_app.as_deref().unwrap_or("reader")),
                format!("motion:{pattern:?}").to_ascii_lowercase(),
            ],
            rule_id: "rule.study.pdf".to_string(),
        });
    }

    // 4d. Gaming window/process active -> Gaming
    if !features.digital_absent && app_matches(ctx.active_app.as_deref(), &["gaming", "steam", "hollow", "game"]) {
        candidates.push(FusionCandidate {
            label: "Gaming".to_string(),
            confidence: 0.88,
            evidence: vec![
                format!("app:{}", ctx.active_app.as_deref().unwrap_or("gaming")),
                format!("motion:{pattern:?}").to_ascii_lowercase(),
            ],
            rule_id: "rule.gaming.active".to_string(),
        });
    }

    // 4e. Browser active -> reading.digital or break.rest (Propose band)
    if !features.digital_absent && app_matches(ctx.active_app.as_deref(), &["browser", "firefox", "chromium", "chrome"]) {
        let (label, conf) = if pattern == MotionPattern::ReadingPosture || !ctx.is_night {
            ("reading.digital", 0.62)
        } else {
            ("break.rest", 0.54)
        };
        candidates.push(FusionCandidate {
            label: label.to_string(),
            confidence: conf,
            evidence: vec![
                "app:browser".to_string(),
                format!("motion:{pattern:?}").to_ascii_lowercase(),
            ],
            rule_id: "rule.browser.digital".to_string(),
        });
    }

    // 5. Additional supportive rules (Propose band)
    if candidates.is_empty()
        && pattern == MotionPattern::Walking
        && zone_matches(ctx.location_zone.as_deref(), "hospital")
        && features.digital_absent
    {
        candidates.push(FusionCandidate {
            label: "clinical.rounds".to_string(),
            confidence: 0.72,
            evidence: vec![
                format!("motion:walking(steps={})", features.steps_count),
                "zone:hospital".to_string(),
                "digital:absent".to_string(),
            ],
            rule_id: "rule.clinical.rounds".to_string(),
        });
    }

    if candidates.is_empty()
        && ctx.is_night
        && features.digital_absent
        && features.accel_mag_std < 0.05
        && features.hr_mean > 0.0
        && features.hr_mean < 62.0
    {
        candidates.push(FusionCandidate {
            label: "sleep".to_string(),
            confidence: 0.78,
            evidence: vec![
                "motion:minimal".to_string(),
                format!("hr:resting({:.0}bpm)", features.hr_mean),
                "digital:absent".to_string(),
                "circadian:night".to_string(),
            ],
            rule_id: "rule.sleep.night".to_string(),
        });
    }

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
    });
    candidates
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
    fn fuses_analog_microscopy_and_physical_reading_with_absence_as_evidence() {
        let micro_ctx = ContextSignals {
            location_zone: Some("cytology_lab".to_string()),
            active_app: None,
            is_night: false,
            nearby_tools: vec!["microscope".to_string()],
            motion_hint: Some(MotionPattern::FineManualWork),
        };
        let top_micro = fuse_top(&base_features(), &micro_ctx);
        assert_eq!(top_micro.label, "clinical.microscopy");
        assert!(top_micro.confidence >= 0.90);
        assert!(top_micro.evidence.iter().any(|e| e == "digital:absent"));

        let read_ctx = ContextSignals {
            location_zone: Some("home_couch".to_string()),
            active_app: None,
            is_night: true,
            nearby_tools: vec![],
            motion_hint: Some(MotionPattern::ReadingPosture),
        };
        let top_read = fuse_top(&base_features(), &read_ctx);
        assert_eq!(top_read.label, "reading.physical");
        assert!(top_read.evidence.iter().any(|e| e == "digital:absent"));
        assert!(top_read.evidence.iter().any(|e| e == "circadian:night"));
    }

    #[test]
    fn fuses_workout_and_coding() {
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
    }
}
