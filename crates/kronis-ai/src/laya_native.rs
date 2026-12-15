use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use ort::environment::Environment;
use ort::session::{builder::GraphOptimizationLevel, Session};
use ort::value::Tensor;
use tokenizers::{EncodeOptions, Tokenizer};

use crate::decision::{
    map_laya_outputs, prepare_laya_prompts, resolve_laya_model_dir, softmax, LayaModelConfig,
};
use crate::error::{AiError, Result};
use crate::system_one::{SystemOneDecisionRequest, SystemOneDecisionResponse};

static ORT_ENV: OnceLock<std::result::Result<Environment, String>> = OnceLock::new();

pub fn resolve_onnxruntime_dylib_path(data_dir: Option<&Path>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(explicit) = std::env::var("ORT_DYLIB_PATH")
        && !explicit.trim().is_empty()
    {
        candidates.push(PathBuf::from(explicit.trim()));
    }
    if let Some(dir) = data_dir {
        candidates.push(dir.join("libonnxruntime.so"));
        candidates.push(dir.join("libonnxruntime.so.1"));
        candidates.push(dir.join("models/libonnxruntime.so"));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("libonnxruntime.so"));
        candidates.push(dir.join("libonnxruntime.so.1"));
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        let h = PathBuf::from(home.trim());
        candidates.push(h.join(".local/lib/libonnxruntime.so"));
        candidates.push(h.join(".local/lib/libonnxruntime.so.1"));
        candidates.push(h.join(".local/share/org.dr42.kronis/libonnxruntime.so"));
        candidates.push(h.join(".cache/kronis/libonnxruntime.so"));
    }
    candidates.extend([
        PathBuf::from("/usr/local/lib/libonnxruntime.so"),
        PathBuf::from("/usr/local/lib64/libonnxruntime.so"),
        PathBuf::from("/usr/lib64/libonnxruntime.so"),
        PathBuf::from("/usr/lib/libonnxruntime.so"),
    ]);
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(root) = manifest_dir.parent().and_then(|p| p.parent()) {
        candidates.push(root.join(".cache/onnxruntime/libonnxruntime.so"));
        candidates.push(root.join(".cache/onnxruntime/libonnxruntime.so.1"));
        #[cfg(target_arch = "x86_64")]
        candidates.push(root.join("services/kronis-systemone/node_modules/onnxruntime-node/bin/napi-v6/linux/x64/libonnxruntime.so.1"));
        #[cfg(target_arch = "aarch64")]
        candidates.push(root.join("services/kronis-systemone/node_modules/onnxruntime-node/bin/napi-v6/linux/arm64/libonnxruntime.so.1"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn ensure_ort_environment(data_dir: Option<&Path>) -> Result<&'static Environment> {
    let res = ORT_ENV.get_or_init(|| {
        let Some(dylib) = resolve_onnxruntime_dylib_path(data_dir) else {
            return Err("libonnxruntime.so not found (set ORT_DYLIB_PATH or place under data_dir/libonnxruntime.so)".into());
        };
        let builder = ort::init_from(&dylib)
            .map_err(|e| format!("ort::init_from({}): {e}", dylib.display()))?;
        builder
            .with_name("kronis-laya")
            .build()
            .map_err(|e| format!("ort env build: {e}"))
    });
    match res {
        Ok(env) => Ok(env),
        Err(msg) => Err(AiError::InvalidConfig(msg.clone())),
    }
}

struct SpecialTokenIds {
    cls: u32,
    sep: u32,
    mask: u32,
    pad: u32,
}

pub struct NativeLayaEngine {
    session: Mutex<Session>,
    tokenizer: Tokenizer,
    config: LayaModelConfig,
    special_ids: SpecialTokenIds,
    model_dir: PathBuf,
}

impl NativeLayaEngine {
    pub fn load_from_dir(model_dir: &Path, intra_threads: usize) -> Result<Self> {
        Self::load_from_dir_with_data(model_dir, None, intra_threads)
    }

    pub fn load_from_dir_with_data(
        model_dir: &Path,
        data_dir: Option<&Path>,
        intra_threads: usize,
    ) -> Result<Self> {
        let env = ensure_ort_environment(data_dir)?;
        let cfg_raw = std::fs::read_to_string(model_dir.join("laya_config.json"))
            .map_err(|e| AiError::InvalidConfig(format!("laya_config.json: {e}")))?;
        let config: LayaModelConfig = serde_json::from_str(&cfg_raw)
            .map_err(|e| AiError::InvalidConfig(format!("invalid laya_config.json: {e}")))?;

        let tokenizer = tokenizers::from_file(model_dir.join("tokenizer/tokenizer.json"))
            .map_err(|e| AiError::InvalidConfig(format!("failed loading Laya tokenizer: {e}")))?;

        let tok_id = |tok: &str| -> Result<u32> {
            tokenizer
                .token_to_id(tok)
                .ok_or_else(|| AiError::InvalidConfig(format!("missing special token {tok}")))
        };
        let special_ids = SpecialTokenIds {
            cls: tok_id("[CLS]")?,
            sep: tok_id("[SEP]")?,
            mask: tok_id("[MASK]")?,
            pad: tok_id("[PAD]")?,
        };

        let threads = intra_threads.clamp(1, 8);
        let session = Session::builder(env)
            .map_err(|e| AiError::InvalidConfig(format!("ort session builder: {e}")))?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(|e| AiError::InvalidConfig(format!("ort opt level: {e}")))?
            .with_memory_pattern(false)
            .map_err(|e| AiError::InvalidConfig(format!("ort mem pattern: {e}")))?
            .with_prepacking(false)
            .map_err(|e| AiError::InvalidConfig(format!("ort prepacking: {e}")))?
            .with_intra_threads(threads)
            .map_err(|e| AiError::InvalidConfig(format!("ort threads: {e}")))?
            .commit_from_file(model_dir.join("laya.onnx"))
            .map_err(|e| AiError::InvalidConfig(format!("failed loading laya.onnx: {e}")))?;

        Ok(Self {
            session: Mutex::new(session),
            tokenizer,
            config,
            special_ids,
            model_dir: model_dir.to_path_buf(),
        })
    }

    pub fn try_load_default(data_dir: Option<&Path>) -> Option<Self> {
        let dir = resolve_laya_model_dir(data_dir)?;
        let threads = std::env::var("KRONIS_LAYA_THREADS")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(2);
        Self::load_from_dir_with_data(&dir, data_dir, threads).ok()
    }

    pub fn model_dir(&self) -> &Path {
        &self.model_dir
    }

    fn encode_no_special(&self, text: &str) -> Result<Vec<u32>> {
        let encodings = self
            .tokenizer
            .encode(text, &EncodeOptions::no_specials())
            .wait()
            .map_err(|e| AiError::InvalidConfig(format!("tokenizer encode failed: {e}")))?;
        Ok(encodings
            .first()
            .map(|e| e.ids().to_vec())
            .unwrap_or_default())
    }

    fn build_sequence(
        &self,
        qtype_name: &str,
        instructions: &str,
        rendered_opts: &[String],
        state_text: &str,
    ) -> Result<(Vec<u32>, Vec<usize>)> {
        let scrub = |s: &str| s.replace("[MASK]", " ");
        let mut head_ids =
            self.encode_no_special(&format!("{qtype_name} question: {}", scrub(instructions)))?;
        let mut opt_ids: Vec<Vec<u32>> = Vec::with_capacity(rendered_opts.len());
        for opt in rendered_opts {
            let mut ids = vec![self.special_ids.mask];
            let mut body = self.encode_no_special(&format!(" {}", scrub(opt)))?;
            if body.len() > 48 {
                body.truncate(48);
            }
            ids.extend(body);
            opt_ids.push(ids);
        }

        let head_max = self.config.head_max_len;
        let total_opts: usize = opt_ids.iter().map(Vec::len).sum();
        let mut opt_budget = head_max as isize - total_opts as isize;
        if opt_budget < 16 {
            let per = ((head_max.saturating_sub(16)) / opt_ids.len().max(1)).max(4);
            for o in &mut opt_ids {
                if o.len() > per {
                    o.truncate(per);
                }
            }
            let total_after: usize = opt_ids.iter().map(Vec::len).sum();
            opt_budget = head_max as isize - total_after as isize;
        }
        let head_keep = (opt_budget.max(8)) as usize;
        if head_ids.len() > head_keep {
            head_ids.truncate(head_keep);
        }

        let mut seq = Vec::with_capacity(self.config.max_len);
        seq.push(self.special_ids.cls);
        seq.extend(&head_ids);
        seq.push(self.special_ids.sep);

        let mut markers = Vec::with_capacity(opt_ids.len());
        for o in &opt_ids {
            markers.push(seq.len());
            seq.extend(o);
        }
        seq.push(self.special_ids.sep);

        let room = self.config.max_len.saturating_sub(seq.len() + 1);
        let mut state_ids = self.encode_no_special(&scrub(state_text))?;
        if state_ids.len() > room {
            state_ids.truncate(room);
        }
        seq.extend(state_ids);
        seq.push(self.special_ids.sep);
        if seq.len() > self.config.max_len {
            seq.truncate(self.config.max_len);
        }
        markers.retain(|&m| m < self.config.max_len);
        Ok((seq, markers))
    }

    pub fn decide(&self, req: &SystemOneDecisionRequest) -> Result<SystemOneDecisionResponse> {
        let model_tag = req
            .model
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("laya-onnx-native");

        let Some(prepared) = prepare_laya_prompts(req) else {
            return Ok(SystemOneDecisionResponse {
                choice: "unknown".to_string(),
                confidence: 0.0,
                scores: Vec::new(),
                model_version: Some(model_tag.to_string()),
                evidence: vec!["laya:no_valid_choices".to_string()],
            });
        };

        let keys: Vec<String> = prepared
            .activity_options
            .iter()
            .map(|(k, _)| k.clone())
            .collect();
        let act_texts: Vec<String> = prepared
            .activity_options
            .iter()
            .map(|(_, v)| v.clone())
            .collect();

        let (act_seq, act_markers) = self.build_sequence(
            "choice",
            &prepared.activity_instructions,
            &act_texts,
            &prepared.state_text,
        )?;
        let (sw_seq, sw_markers) = self.build_sequence(
            "noul",
            &prepared.switch_instructions,
            &prepared.switch_options,
            &prepared.state_text,
        )?;
        if act_markers.len() != act_texts.len() || sw_markers.len() != prepared.switch_options.len() {
            return Err(AiError::InvalidConfig(format!(
                "Laya options exceed head_max_len={}",
                self.config.head_max_len
            )));
        }

        let n = 2usize;
        let l = act_seq.len().max(sw_seq.len());
        let k = 2usize.max(act_markers.len()).max(sw_markers.len());
        let n_tokens = act_seq.len() + sw_seq.len();

        let mut input_ids = vec![i64::from(self.special_ids.pad); n * l];
        let mut attention_mask = vec![0i64; n * l];
        let mut marker_pos = vec![0i64; n * k];
        let mut marker_mask = vec![false; n * k];
        let qtypes = vec![0i64, 2i64]; // choice=0, noul=2

        for (row_idx, (seq, markers)) in [(&act_seq, &act_markers), (&sw_seq, &sw_markers)]
            .into_iter()
            .enumerate()
        {
            for (j, &tok) in seq.iter().enumerate() {
                input_ids[row_idx * l + j] = i64::from(tok);
                attention_mask[row_idx * l + j] = 1;
            }
            for (j, &m) in markers.iter().enumerate() {
                marker_pos[row_idx * k + j] = m as i64;
                marker_mask[row_idx * k + j] = true;
            }
        }

        let t0 = std::time::Instant::now();
        let t_input_ids = Tensor::from_array(([n, l], input_ids))
            .map_err(|e| AiError::InvalidConfig(format!("ort input_ids tensor: {e}")))?;
        let t_attention = Tensor::from_array(([n, l], attention_mask))
            .map_err(|e| AiError::InvalidConfig(format!("ort attention tensor: {e}")))?;
        let t_marker_pos = Tensor::from_array(([n, k], marker_pos))
            .map_err(|e| AiError::InvalidConfig(format!("ort marker_pos tensor: {e}")))?;
        let t_marker_mask = Tensor::from_array(([n, k], marker_mask))
            .map_err(|e| AiError::InvalidConfig(format!("ort marker_mask tensor: {e}")))?;
        let t_qtype = Tensor::from_array(([n], qtypes))
            .map_err(|e| AiError::InvalidConfig(format!("ort qtype tensor: {e}")))?;

        let act_logits_slice;
        let sw_logits_slice;
        {
            let mut session = self
                .session
                .lock()
                .map_err(|_| AiError::InvalidConfig("Laya session lock poisoned".into()))?;
            let outputs = session
                .run(ort::inputs! {
                    "input_ids" => t_input_ids,
                    "attention_mask" => t_attention,
                    "marker_pos" => t_marker_pos,
                    "marker_mask" => t_marker_mask,
                    "qtype" => t_qtype,
                })
                .map_err(|e| AiError::InvalidConfig(format!("ort run failed: {e}")))?;

            let (_, logits_data) = outputs["logits"]
                .try_extract_tensor::<f32>()
                .map_err(|e| AiError::InvalidConfig(format!("ort logits extract failed: {e}")))?;

            let act_len = act_markers.len();
            let sw_len = sw_markers.len();
            let act_temp = self.config.temperature_for(0, act_len);
            let sw_temp = self.config.temperature_for(2, sw_len);

            act_logits_slice = logits_data[0..act_len]
                .iter()
                .map(|&v| v / act_temp)
                .collect::<Vec<f32>>();
            sw_logits_slice = logits_data[k..k + sw_len]
                .iter()
                .map(|&v| v / sw_temp)
                .collect::<Vec<f32>>();
        }
        let elapsed_ms = t0.elapsed().as_millis();

        let act_probs = softmax(&act_logits_slice);
        let sw_probs = softmax(&sw_logits_slice);
        let switch_noul = ((sw_probs.get(1).copied().unwrap_or(0.0)) * 10_000.0).round() / 10_000.0;

        let mut resp = map_laya_outputs(&keys, &act_probs, switch_noul, n_tokens, model_tag);
        resp.evidence.push(format!("latency_ms:{elapsed_ms}"));
        resp.evidence.push("runtime:rust_ort".to_string());
        Ok(resp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fusion::MotionPattern;
    use crate::system_one::{SystemOneChoiceOption, SystemOneStatePacket};

    #[test]
    fn native_rust_laya_matches_cached_onnx_model_when_present() {
        let Some(engine) = NativeLayaEngine::try_load_default(None) else {
            // Skip cleanly on CI / hosts without downloaded HuggingFace laya.onnx cache
            return;
        };

        let make_choices = || {
            vec![
                SystemOneChoiceOption {
                    label: "coding".to_string(),
                    context_group: Some("work".to_string()),
                    usage_count: 5,
                    recent_titles: vec!["Coding".to_string()],
                },
                SystemOneChoiceOption {
                    label: "break.rest".to_string(),
                    context_group: None,
                    usage_count: 8,
                    recent_titles: vec!["Rest".to_string()],
                },
                SystemOneChoiceOption {
                    label: "break.meal".to_string(),
                    context_group: None,
                    usage_count: 6,
                    recent_titles: vec!["Lunch".to_string(), "Coffee".to_string()],
                },
                SystemOneChoiceOption {
                    label: "chores".to_string(),
                    context_group: Some("home".to_string()),
                    usage_count: 4,
                    recent_titles: vec![],
                },
            ]
        };

        let vscode_req = SystemOneDecisionRequest {
            model: Some("laya-onnx".to_string()),
            state: SystemOneStatePacket {
                cluster_id: "cluster-phys-0001".to_string(),
                cluster_stability: 0.9,
                motion_pattern: MotionPattern::TypingLike,
                location_zone: "home".to_string(),
                active_app: Some("vscode".to_string()),
                active_app_group: "ide".to_string(),
                circadian_band: "night".to_string(),
                digital_absent: false,
                hr_mean: 72.0,
                steps_count: 0,
                active_block: Some("chores".to_string()),
                active_block_duration_min: Some(15),
                concrete_signals: vec!["active_app:vscode".to_string()],
                pattern_priors: vec![],
                recent_rejections: vec![],
            },
            choices: make_choices(),
        };
        let vscode_resp = engine.decide(&vscode_req).expect("vscode decide");
        assert_eq!(vscode_resp.choice, "coding");
        assert!(vscode_resp.evidence.iter().any(|e| e == "runtime:rust_ort"));

        let idle_req = SystemOneDecisionRequest {
            model: Some("laya-onnx".to_string()),
            state: SystemOneStatePacket {
                cluster_id: "cluster-phys-0000".to_string(),
                cluster_stability: 0.9,
                motion_pattern: MotionPattern::Still,
                location_zone: "home".to_string(),
                active_app: None,
                active_app_group: "none".to_string(),
                circadian_band: "night".to_string(),
                digital_absent: true,
                hr_mean: 70.0,
                steps_count: 0,
                active_block: Some("chores".to_string()),
                active_block_duration_min: Some(15),
                concrete_signals: vec![],
                pattern_priors: vec![],
                recent_rejections: vec![],
            },
            choices: make_choices(),
        };
        let idle_resp = engine.decide(&idle_req).expect("idle decide");
        assert_eq!(idle_resp.choice, "unknown");
        assert!(idle_resp.evidence.iter().any(|e| e == "laya:stay"));
    }
}
