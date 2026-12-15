use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::system_one::{
    SystemOneChoiceOption, SystemOneChoiceScore, SystemOneDecisionRequest,
    SystemOneDecisionResponse, SystemOneStatePacket,
};

const MAX_LAYA_CHOICES: usize = 8;

#[derive(Debug, Clone)]
pub struct CuratedChoice {
    pub label: String,
    pub description: String,
}

#[derive(Debug, Clone)]
pub struct PreparedLayaPrompts {
    pub state_text: String,
    pub activity_instructions: String,
    pub activity_options: Vec<(String, String)>, // (key, rendered_text)
    pub switch_instructions: String,
    pub switch_options: Vec<String>,
}

fn known_choice_hint(label: &str) -> Option<&'static str> {
    match label.trim().to_ascii_lowercase().as_str() {
        "focus" => Some("focused deep work, problem solving, or concentration"),
        "coding" => Some("programming in IDE, vscode, terminal, code editor"),
        "debugging" => Some("debugging software, logs, tests"),
        "research" => Some("researching documentation, papers, technical exploration"),
        "writing" => Some("writing documents, notes, prose"),
        "reading" => Some("reading books, PDF documents, or web articles"),
        "study" | "study.pdf" => Some("studying PDFs, textbooks, course material"),
        "study.flashcards" | "study.anki" => Some("reviewing flashcards or active recall"),
        "study.lecture" | "study.video" => Some("watching lecture video or class"),
        "study.exam" => Some("exam preparation and practice questions"),
        "meeting" => Some("attending meeting, call, or conference"),
        "conference" => Some("attending conference, lecture, or meeting"),
        "email" => Some("reading and writing email"),
        "admin" | "admin.general" | "admin.academic" => {
            Some("administrative paperwork, forms, or planning")
        }
        "chores" => Some("household chores, waking up, getting ready, errands"),
        "cooking" => Some("cooking food in kitchen"),
        "break.meal" => Some("eating lunch, dinner, breakfast, or coffee"),
        "break.rest" => Some("deliberate relaxation break, reclining, or resting"),
        "break.walk" => Some("taking a short walk outside or around"),
        "commute" => Some("commuting or travelling"),
        "workout" => Some("physical exercise or workout"),
        "sleep" => Some("sleeping in bed, minimal motion, resting HR"),
        "gaming" => Some("playing video game"),
        "clinical.rounds" => Some("walking hospital clinical rounds"),
        "clinical.opd" => Some("outpatient clinic duty"),
        "clinical.ot" => Some("operating theatre procedure"),
        "clinical.microscopy" => Some("microscopy or lab slide inspection"),
        "clinical.admin" => Some("clinical administrative documentation"),
        "study.pathology" | "study.medical" => {
            Some("studying medical textbooks, PDFs, or slides")
        }
        _ => None,
    }
}

fn sanitize_title_hint(title: &str, label: &str) -> Option<String> {
    let clean = title.trim();
    if clean.is_empty() || clean.eq_ignore_ascii_case(label) || clean.len() > 28 {
        return None;
    }
    Some(clean.to_string())
}

fn describe_choice(opt: &SystemOneChoiceOption) -> String {
    let base = known_choice_hint(&opt.label).map(str::to_string);
    let titles: Vec<String> = opt
        .recent_titles
        .iter()
        .filter_map(|t| sanitize_title_hint(t, &opt.label))
        .take(2)
        .collect();

    if let Some(b) = base {
        if titles.is_empty() {
            b
        } else {
            format!("{b} ({})", titles.join(", "))
        }
    } else if !titles.is_empty() {
        format!(
            "{}: {}",
            opt.label.replace(['.', '_'], " "),
            titles.join(", ")
        )
    } else if let Some(ref grp) = opt.context_group
        && !grp.trim().is_empty()
    {
        format!("{} at {}", opt.label.replace(['.', '_'], " "), grp.trim())
    } else {
        opt.label.replace(['.', '_'], " ")
    }
}

fn context_relevant_labels(state: &SystemOneStatePacket) -> Vec<&'static str> {
    let mut out = Vec::new();
    let app_group = state.active_app_group.to_ascii_lowercase();
    let app = state
        .active_app
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    let zone = state.location_zone.to_ascii_lowercase();

    if !state.digital_absent {
        if app_group == "ide" || app_group == "terminal" {
            out.extend(["coding", "debugging", "focus", "research"]);
        }
        if app_group == "reader" {
            out.extend(["reading", "study", "study.pdf"]);
        }
        if app_group == "anki" {
            out.extend(["study.flashcards", "study"]);
        }
        if app_group == "gaming" {
            out.push("gaming");
        }
        if app_group == "browser" {
            out.extend(["reading", "research", "admin", "study"]);
        }
        if app.contains("conference") || app.contains("meet") || app.contains("zoom") {
            out.extend(["meeting", "conference"]);
        }
    }
    if zone.contains("hospital") || zone.contains("clinic") || zone.contains("lab") {
        out.extend([
            "clinical.rounds",
            "clinical.microscopy",
            "study.medical",
            "meeting",
        ]);
    }
    if format!("{:?}", state.motion_pattern).eq_ignore_ascii_case("HighExertion")
        || zone.contains("gym")
    {
        out.push("workout");
    }
    if state.circadian_band.eq_ignore_ascii_case("night") && state.digital_absent {
        out.push("sleep");
    }
    out
}

/// Curates up to 8 context-relevant, user-frequency-ranked candidate choices (excluding
/// `active_block` and `recent_rejections`) for native Laya inference.
pub fn select_distinct_choices(req: &SystemOneDecisionRequest) -> Vec<SystemOneChoiceOption> {
    let rejected: HashSet<String> = req
        .state
        .recent_rejections
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .collect();
    let active_lower = req
        .state
        .active_block
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();

    let mut ordered_keys: Vec<String> = Vec::new();
    let mut by_lower: HashMap<String, SystemOneChoiceOption> = HashMap::new();
    for ch in &req.choices {
        let trimmed = ch.label.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower == "unknown"
            || lower == "wrong label"
            || lower == active_lower
            || rejected.contains(&lower)
            || by_lower.contains_key(&lower)
        {
            continue;
        }
        ordered_keys.push(lower.clone());
        by_lower.insert(
            lower,
            SystemOneChoiceOption {
                label: trimmed.to_string(),
                context_group: ch.context_group.clone(),
                usage_count: ch.usage_count,
                recent_titles: ch.recent_titles.clone(),
            },
        );
    }

    let mut selected: Vec<SystemOneChoiceOption> = Vec::new();
    let mut picked: HashSet<String> = HashSet::new();
    let push_opt = |raw_label: &str,
                    selected: &mut Vec<SystemOneChoiceOption>,
                    picked: &mut HashSet<String>| {
        if selected.len() >= MAX_LAYA_CHOICES {
            return;
        }
        let lower = raw_label.trim().to_ascii_lowercase();
        if lower.is_empty()
            || lower == "unknown"
            || lower == active_lower
            || rejected.contains(&lower)
            || picked.contains(&lower)
        {
            return;
        }
        if let Some(entry) = by_lower.get(&lower) {
            picked.insert(lower);
            selected.push(entry.clone());
        }
    };

    for c in context_relevant_labels(&req.state) {
        push_opt(c, &mut selected, &mut picked);
    }
    for p in &req.state.pattern_priors {
        if p.prior_score >= 0.48 {
            push_opt(&p.label, &mut selected, &mut picked);
        }
    }
    for key in &ordered_keys {
        if let Some(entry) = by_lower.get(key)
            && entry.usage_count > 0
        {
            push_opt(&entry.label, &mut selected, &mut picked);
        }
    }
    for c in [
        "focus",
        "coding",
        "reading",
        "study",
        "break.meal",
        "break.rest",
        "chores",
        "workout",
        "sleep",
    ] {
        push_opt(c, &mut selected, &mut picked);
    }
    for key in &ordered_keys {
        if selected.len() >= MAX_LAYA_CHOICES {
            break;
        }
        if let Some(entry) = by_lower.get(key) {
            push_opt(&entry.label, &mut selected, &mut picked);
        }
    }

    selected
}

pub fn build_observable_context_text(state: &SystemOneStatePacket) -> String {
    let zone = if state.location_zone.trim().is_empty() {
        "desk"
    } else {
        state.location_zone.trim()
    };
    let tod = if state.circadian_band.trim().is_empty() {
        "day"
    } else {
        state.circadian_band.trim()
    };
    let motion_raw = format!("{:?}", state.motion_pattern).to_ascii_lowercase();
    let motion = match state.motion_pattern {
        crate::fusion::MotionPattern::FineManualWork => "fine manual work",
        crate::fusion::MotionPattern::ReadingPosture => "reading posture",
        crate::fusion::MotionPattern::TypingLike => "typing",
        crate::fusion::MotionPattern::HighExertion => "high exertion",
        crate::fusion::MotionPattern::Walking => "walking",
        crate::fusion::MotionPattern::Still => "still",
    };

    let comp_part = if state.digital_absent {
        "Screen is off and user is away from desk".to_string()
    } else {
        let app = state
            .active_app
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                if state.active_app_group.is_empty() || state.active_app_group == "none" {
                    "computer"
                } else {
                    state.active_app_group.as_str()
                }
            });
        if !state.active_app_group.is_empty() && state.active_app_group != "none" {
            format!("User is actively on computer using {app} ({})", state.active_app_group)
        } else {
            format!("User is actively on computer using {app}")
        }
    };

    let _ = motion_raw;
    let effective_posture = if !state.digital_absent && motion == "still" {
        "working at desk"
    } else {
        motion
    };
    let mut parts = vec![
        format!("{comp_part} in {zone} during {tod}."),
        format!("Posture is {effective_posture}."),
    ];
    if state.steps_count > 0 {
        parts.push(format!("Steps observed: {}.", state.steps_count));
    }
    if state.hr_mean > 0.0 {
        parts.push(format!("Heart rate: {} bpm.", state.hr_mean.round() as i64));
    }
    parts.join(" ")
}

pub fn prepare_laya_prompts(req: &SystemOneDecisionRequest) -> Option<PreparedLayaPrompts> {
    let chosen = select_distinct_choices(req);
    if chosen.is_empty() {
        return None;
    }
    let state_text = build_observable_context_text(&req.state);

    let mut activity_options = Vec::with_capacity(chosen.len() + 1);
    activity_options.push((
        "continue_current".to_string(),
        "continue_current: screen off, away from desk, idle, or no clear new switch".to_string(),
    ));
    for opt in chosen {
        let desc = describe_choice(&opt);
        activity_options.push((opt.label.clone(), format!("{}: {desc}", opt.label)));
    }

    Some(PreparedLayaPrompts {
        state_text,
        activity_instructions:
            "Which activity best fits the observable computer, location, and movement evidence, or continue_current if unclear?"
                .to_string(),
        activity_options,
        switch_instructions:
            "Does concrete app, location, or movement evidence prove the user switched to a new activity?"
                .to_string(),
        switch_options: vec![
            "false: Idle, sedentary, screen off, or ambiguous context".to_string(),
            "true: Strong active app, posture, or HR evidence of a new activity".to_string(),
        ],
    })
}

pub fn map_laya_outputs(
    keys: &[String],
    activity_probs: &[f32],
    switch_prob: f32,
    input_tokens: usize,
    model_tag: &str,
) -> SystemOneDecisionResponse {
    if keys.is_empty() || activity_probs.len() != keys.len() {
        return SystemOneDecisionResponse {
            choice: "unknown".to_string(),
            confidence: 0.0,
            scores: Vec::new(),
            model_version: Some(model_tag.to_string()),
            evidence: vec!["laya:no_choice".to_string()],
        };
    }

    let mut stay_prob = 0.0f32;
    let mut scores: Vec<SystemOneChoiceScore> = Vec::new();
    let mut best_label = "continue_current".to_string();
    let mut best_prob = -1.0f32;

    for (k, &p) in keys.iter().zip(activity_probs.iter()) {
        let rounded = (p * 10_000.0).round() / 10_000.0;
        if p > best_prob {
            best_prob = p;
            best_label = k.clone();
        }
        if k == "continue_current" {
            stay_prob = rounded;
        } else {
            scores.push(SystemOneChoiceScore {
                label: k.clone(),
                probability: rounded,
            });
        }
    }

    scores.sort_by(|a, b| {
        b.probability
            .partial_cmp(&a.probability)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    scores.truncate(6);

    let top_alt = scores.first().map(|s| s.probability).unwrap_or(0.0);
    if best_label == "continue_current" || stay_prob >= top_alt {
        return SystemOneDecisionResponse {
            choice: "unknown".to_string(),
            confidence: 0.0,
            scores,
            model_version: Some(model_tag.to_string()),
            evidence: vec![
                "laya:stay".to_string(),
                format!("laya:stay_p={stay_prob:.2}"),
                format!("laya:switch_noul={switch_prob:.2}"),
                format!("tokens:{input_tokens}"),
            ],
        };
    }

    let answer_conf = (best_prob.max(0.0) * 10_000.0).round() / 10_000.0;
    let calibrated = if switch_prob < 0.55 {
        answer_conf.min((answer_conf * 0.45 + switch_prob * 0.25).max(0.18))
    } else {
        answer_conf
    };

    SystemOneDecisionResponse {
        choice: best_label,
        confidence: calibrated.clamp(0.0, 1.0),
        scores,
        model_version: Some(model_tag.to_string()),
        evidence: vec![
            format!("laya:p={answer_conf:.2}"),
            format!("laya:switch_noul={switch_prob:.2}"),
            format!("tokens:{input_tokens}"),
        ],
    }
}

/// Resolves a local cached or configured Laya ONNX directory (`laya.onnx` + `laya_config.json` +
/// `tokenizer/tokenizer.json`).
pub fn resolve_laya_model_dir(data_dir: Option<&Path>) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(env_dir) = std::env::var("KRONIS_LAYA_MODEL_DIR")
        && !env_dir.trim().is_empty()
    {
        candidates.push(PathBuf::from(env_dir.trim()));
    }
    if let Some(dir) = data_dir {
        candidates.push(dir.join("models/laya-onnx"));
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        let h = PathBuf::from(home.trim());
        candidates.push(h.join(".cache/receptron-laya/receptron--laya-onnx/main"));
        candidates.push(h.join(".cache/kronis/laya-onnx"));
    }

    candidates.into_iter().find(|p| {
        p.join("laya.onnx").is_file()
            && p.join("laya.onnx.data").is_file()
            && p.join("laya_config.json").is_file()
            && p.join("tokenizer/tokenizer.json").is_file()
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct LayaModelConfig {
    pub max_len: usize,
    pub head_max_len: usize,
    pub temperature: Vec<f32>,
    #[serde(default)]
    pub temperature_by_options: HashMap<String, f32>,
}

impl LayaModelConfig {
    pub fn temperature_for(&self, qtype: i64, k: usize) -> f32 {
        let qname = match qtype {
            0 => "choice",
            1 => "score",
            _ => "noul",
        };
        let bucket = if k <= 2 {
            "2"
        } else if k <= 5 {
            "3-5"
        } else if k <= 10 {
            "6-10"
        } else {
            "11+"
        };
        let key = format!("{qname}:{bucket}");
        let raw = self
            .temperature_by_options
            .get(&key)
            .copied()
            .filter(|v| v.is_finite())
            .or_else(|| self.temperature.get(qtype as usize).copied().filter(|v| v.is_finite()))
            .unwrap_or(1.0);
        raw.clamp(0.5, 5.0)
    }
}

pub fn softmax(logits: &[f32]) -> Vec<f32> {
    if logits.is_empty() {
        return Vec::new();
    }
    let zmax = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let exps: Vec<f32> = logits.iter().map(|&v| (v - zmax).exp()).collect();
    let sum: f32 = exps.iter().sum();
    if sum <= 0.0 || !sum.is_finite() {
        return vec![1.0 / (logits.len() as f32); logits.len()];
    }
    exps.into_iter().map(|v| v / sum).collect()
}
