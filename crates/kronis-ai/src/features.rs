use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::{AiError, Result};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TelemetryEvent {
    pub ts_ms: i64,
    #[serde(alias = "type")]
    pub kind: String,
    #[serde(default)]
    pub values: Vec<f64>,
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub flag: Option<bool>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl TelemetryEvent {
    pub fn magnitude_3d(&self) -> Option<f64> {
        if self.values.len() >= 3 {
            let (x, y, z) = (self.values[0], self.values[1], self.values[2]);
            return Some((x * x + y * y + z * z).sqrt());
        }
        let x = self.extra.get("x").and_then(Value::as_f64)?;
        let y = self.extra.get("y").and_then(Value::as_f64)?;
        let z = self.extra.get("z").and_then(Value::as_f64)?;
        Some((x * x + y * y + z * z).sqrt())
    }

    pub fn scalar(&self) -> Option<f64> {
        self.value
            .or_else(|| self.values.first().copied())
            .or_else(|| self.extra.get("bpm").and_then(Value::as_f64))
            .or_else(|| self.extra.get("count").and_then(Value::as_f64))
    }

    pub fn is_worn_state(&self) -> Option<bool> {
        if let Some(f) = self.flag {
            // For `offbody`, `flag == true` means off-body (not worn)
            if self.kind == "offbody" {
                return Some(!f);
            }
            return Some(f);
        }
        if let Some(v) = self.scalar()
            && self.kind == "offbody" {
                return Some(v == 0.0);
            }
        if let Some(s) = self.state.as_deref() {
            let lower = s.to_ascii_lowercase();
            return match lower.as_str() {
                "worn" | "onbody" | "on_body" | "false" => Some(true),
                "offbody" | "off_body" | "true" => Some(false),
                _ => None,
            };
        }
        self.extra.get("worn").and_then(Value::as_bool)
    }

    pub fn is_screen_on_state(&self) -> Option<bool> {
        if let Some(f) = self.flag {
            return Some(f);
        }
        if let Some(s) = self.state.as_deref() {
            let lower = s.to_ascii_lowercase();
            return match lower.as_str() {
                "on" | "interactive" | "unlocked" | "true" => Some(true),
                "off" | "ambient" | "doze" | "locked" | "false" => Some(false),
                _ => None,
            };
        }
        if let Some(v) = self.scalar() {
            return Some(v > 0.0);
        }
        self.extra.get("screen_on").and_then(Value::as_bool)
    }
}

#[derive(Debug, Deserialize)]
struct BatchLine {
    #[serde(default)]
    schema: Option<u32>,
    #[serde(default)]
    samples: Vec<LegacySample>,
    #[serde(default)]
    events: Vec<TelemetryEvent>,
}

#[derive(Debug, Deserialize)]
struct LegacySample {
    ts_ms: i64,
    ax: f64,
    ay: f64,
    az: f64,
    #[serde(default)]
    gx: Option<f64>,
    #[serde(default)]
    gy: Option<f64>,
    #[serde(default)]
    gz: Option<f64>,
    #[serde(default)]
    hr: Option<f64>,
}

/// Loads `TelemetryEvent`s from a `.jsonl` file containing either hub `TelemetryBatch`
/// lines (schema 1 or 2) or standalone `TelemetryEvent` lines.
pub fn load_events_from_jsonl(path: &Path) -> Result<Vec<TelemetryEvent>> {
    let file = File::open(path)?;
    let reader = BufReader::new(file);
    let mut events = Vec::new();

    for line in reader.lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(batch) = serde_json::from_str::<BatchLine>(trimmed) {
            if batch.schema == Some(2) || !batch.events.is_empty() {
                events.extend(batch.events);
                continue;
            }
            if batch.schema == Some(1) || !batch.samples.is_empty() {
                for s in batch.samples {
                    events.push(TelemetryEvent {
                        ts_ms: s.ts_ms,
                        kind: "accel".to_string(),
                        values: vec![s.ax, s.ay, s.az],
                        value: None,
                        state: None,
                        flag: None,
                        extra: Map::new(),
                    });
                    if let (Some(gx), Some(gy), Some(gz)) = (s.gx, s.gy, s.gz) {
                        events.push(TelemetryEvent {
                            ts_ms: s.ts_ms,
                            kind: "gyro".to_string(),
                            values: vec![gx, gy, gz],
                            value: None,
                            state: None,
                            flag: None,
                            extra: Map::new(),
                        });
                    }
                    if let Some(hr) = s.hr {
                        events.push(TelemetryEvent {
                            ts_ms: s.ts_ms,
                            kind: "heart_rate".to_string(),
                            values: vec![hr],
                            value: Some(hr),
                            state: None,
                            flag: None,
                            extra: Map::new(),
                        });
                    }
                }
                continue;
            }
        }
        let ev: TelemetryEvent = serde_json::from_str(trimmed)?;
        events.push(ev);
    }

    Ok(events)
}

/// Recursively loads all `.jsonl` files under `dir`, sorted by path and timestamp.
pub fn load_events_from_dir(dir: &Path) -> Result<Vec<TelemetryEvent>> {
    let mut paths = Vec::new();
    collect_jsonl_paths(dir, &mut paths)?;
    paths.sort();

    let mut all = Vec::new();
    for p in paths {
        let mut evs = load_events_from_jsonl(&p)?;
        all.append(&mut evs);
    }
    all.sort_by_key(|e| e.ts_ms);
    Ok(all)
}

fn collect_jsonl_paths(dir: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_jsonl_paths(&path, out)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some("jsonl") {
            out.push(path);
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct WindowConfig {
    pub window_ms: i64,
    pub step_ms: i64,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            window_ms: 5_000,
            step_ms: 2_500,
        }
    }
}

impl WindowConfig {
    pub fn new(window_ms: i64, step_ms: i64) -> Result<Self> {
        if window_ms <= 0 || step_ms <= 0 {
            return Err(AiError::InvalidConfig(
                "window_ms and step_ms must be positive".into(),
            ));
        }
        Ok(Self { window_ms, step_ms })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FeatureVector {
    pub accel_mag_mean: f64,
    pub accel_mag_std: f64,
    pub accel_mag_max: f64,
    pub accel_mag_zcr: f64,
    pub gyro_mag_mean: f64,
    pub gyro_mag_std: f64,
    pub hr_mean: f64,
    pub hr_std: f64,
    pub steps_count: u64,
    pub worn_ratio: f64,
    pub screen_on_ratio: f64,
    pub digital_absent: bool,
}

impl FeatureVector {
    pub fn as_vec(&self) -> Vec<f64> {
        vec![
            self.accel_mag_mean,
            self.accel_mag_std,
            self.accel_mag_max,
            self.accel_mag_zcr,
            self.gyro_mag_mean,
            self.gyro_mag_std,
            self.hr_mean,
            self.hr_std,
            self.steps_count as f64,
            self.worn_ratio,
            self.screen_on_ratio,
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FeatureWindow {
    pub start_ms: i64,
    pub end_ms: i64,
    pub event_count: usize,
    pub features: FeatureVector,
}

fn mean_and_std(vals: &[f64]) -> (f64, f64) {
    if vals.is_empty() {
        return (0.0, 0.0);
    }
    let n = vals.len() as f64;
    let mean = vals.iter().sum::<f64>() / n;
    let var = vals
        .iter()
        .map(|v| {
            let d = v - mean;
            d * d
        })
        .sum::<f64>()
        / n;
    (mean, var.sqrt())
}

fn mean_centered_zcr(vals: &[f64], mean: f64) -> f64 {
    if vals.len() < 2 {
        return 0.0;
    }
    let mut crossings = 0usize;
    let mut prev = vals[0] - mean;
    for &v in &vals[1..] {
        let cur = v - mean;
        if (prev >= 0.0 && cur < 0.0) || (prev < 0.0 && cur >= 0.0) {
            crossings += 1;
        }
        prev = cur;
    }
    crossings as f64 / (vals.len() - 1) as f64
}

/// Extracts sliding feature windows (`window_ms`, `step_ms`) over schema-2 telemetry events.
pub fn extract_windows(
    events: &[TelemetryEvent],
    config: &WindowConfig,
) -> Result<Vec<FeatureWindow>> {
    if config.window_ms <= 0 || config.step_ms <= 0 {
        return Err(AiError::InvalidConfig(
            "window_ms and step_ms must be positive".into(),
        ));
    }
    if events.is_empty() {
        return Ok(Vec::new());
    }

    let mut sorted = events.to_vec();
    sorted.sort_by_key(|e| e.ts_ms);

    let min_ts = sorted[0].ts_ms;
    let max_ts = sorted[sorted.len() - 1].ts_ms;

    let mut windows = Vec::new();
    let mut win_start = min_ts;
    let mut left_idx = 0usize;

    // Carry forward stateful binary indicators across windows if no new transitions occur inside a window.
    let mut last_known_worn: Option<bool> = None;
    let mut last_known_screen_on: Option<bool> = None;
    let mut state_scan_idx = 0usize;

    while win_start <= max_ts {
        let win_end = win_start.saturating_add(config.window_ms);

        while state_scan_idx < sorted.len() && sorted[state_scan_idx].ts_ms < win_start {
            let ev = &sorted[state_scan_idx];
            if ev.kind == "offbody" {
                if let Some(w) = ev.is_worn_state() {
                    last_known_worn = Some(w);
                }
            } else if ev.kind == "screen"
                && let Some(s) = ev.is_screen_on_state() {
                    last_known_screen_on = Some(s);
                }
            state_scan_idx += 1;
        }

        while left_idx < sorted.len() && sorted[left_idx].ts_ms < win_start {
            left_idx += 1;
        }

        let mut right_idx = left_idx;
        while right_idx < sorted.len() && sorted[right_idx].ts_ms < win_end {
            right_idx += 1;
        }

        let slice = &sorted[left_idx..right_idx];
        if !slice.is_empty() {
            let mut accel_mags = Vec::new();
            let mut gyro_mags = Vec::new();
            let mut hrs = Vec::new();
            let mut steps_count = 0u64;
            let mut step_counter_min: Option<u64> = None;
            let mut step_counter_max: Option<u64> = None;
            let mut worn_samples = Vec::new();
            let mut screen_samples = Vec::new();

            for ev in slice {
                match ev.kind.as_str() {
                    "accel" => {
                        if let Some(m) = ev.magnitude_3d() {
                            accel_mags.push(m);
                        }
                    }
                    "gyro" => {
                        if let Some(m) = ev.magnitude_3d() {
                            gyro_mags.push(m);
                        }
                    }
                    "heart_rate" | "hr" => {
                        if let Some(hr) = ev.scalar() {
                            hrs.push(hr);
                        }
                    }
                    "step" => {
                        steps_count += 1;
                    }
                    "steps" => {
                        if let Some(val) = ev.scalar()
                            && val >= 0.0 {
                                let c = val.round() as u64;
                                step_counter_min =
                                    Some(step_counter_min.map_or(c, |m| m.min(c)));
                                step_counter_max =
                                    Some(step_counter_max.map_or(c, |m| m.max(c)));
                            }
                    }
                    "offbody" => {
                        if let Some(w) = ev.is_worn_state() {
                            worn_samples.push(if w { 1.0 } else { 0.0 });
                        }
                    }
                    "screen" => {
                        if let Some(s) = ev.is_screen_on_state() {
                            screen_samples.push(if s { 1.0 } else { 0.0 });
                        }
                    }
                    _ => {}
                }
            }

            if let (Some(cmin), Some(cmax)) = (step_counter_min, step_counter_max) {
                if cmax > cmin {
                    steps_count = steps_count.max(cmax - cmin);
                } else if steps_count == 0 && slice.iter().filter(|e| e.kind == "steps").count() == 1
                {
                    steps_count = cmax;
                }
            }

            let (accel_mag_mean, accel_mag_std) = mean_and_std(&accel_mags);
            let accel_mag_max = accel_mags
                .iter()
                .copied()
                .fold(0.0_f64, |acc, x| acc.max(x));
            let accel_mag_zcr = mean_centered_zcr(&accel_mags, accel_mag_mean);

            let (gyro_mag_mean, gyro_mag_std) = mean_and_std(&gyro_mags);
            let (hr_mean, hr_std) = mean_and_std(&hrs);

            let worn_ratio = if !worn_samples.is_empty() {
                worn_samples.iter().sum::<f64>() / worn_samples.len() as f64
            } else if let Some(w) = last_known_worn {
                if w { 1.0 } else { 0.0 }
            } else if !accel_mags.is_empty() || !hrs.is_empty() {
                1.0
            } else {
                0.0
            };

            let screen_on_ratio = if !screen_samples.is_empty() {
                screen_samples.iter().sum::<f64>() / screen_samples.len() as f64
            } else if let Some(s) = last_known_screen_on {
                if s { 1.0 } else { 0.0 }
            } else {
                0.0
            };

            let digital_absent = screen_on_ratio <= 0.05;

            windows.push(FeatureWindow {
                start_ms: win_start,
                end_ms: win_end,
                event_count: slice.len(),
                features: FeatureVector {
                    accel_mag_mean,
                    accel_mag_std,
                    accel_mag_max,
                    accel_mag_zcr,
                    gyro_mag_mean,
                    gyro_mag_std,
                    hr_mean,
                    hr_std,
                    steps_count,
                    worn_ratio,
                    screen_on_ratio,
                    digital_absent,
                },
            });
        }

        win_start = win_start.saturating_add(config.step_ms);
    }

    Ok(windows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(ts_ms: i64, kind: &str, values: Vec<f64>) -> TelemetryEvent {
        TelemetryEvent {
            ts_ms,
            kind: kind.to_string(),
            values,
            value: None,
            state: None,
            flag: None,
            extra: Map::new(),
        }
    }

    #[test]
    fn extracts_windowed_features_and_digital_absent_flag() {
        let mut events = Vec::new();
        for i in 0..20 {
            let ts = 10_000 + i * 250;
            let osc = if i % 2 == 0 { 10.5 } else { 9.1 };
            events.push(ev(ts, "accel", vec![0.0, 0.0, osc]));
            events.push(ev(ts, "gyro", vec![0.1, 0.2, 0.0]));
        }
        events.push(ev(10_500, "heart_rate", vec![72.0]));
        events.push(ev(12_500, "heart_rate", vec![76.0]));
        events.push(ev(11_000, "step", vec![]));
        events.push(ev(12_000, "step", vec![]));
        events.push(TelemetryEvent {
            ts_ms: 10_100,
            kind: "offbody".to_string(),
            values: vec![],
            value: None,
            state: Some("worn".to_string()),
            flag: Some(false),
            extra: Map::new(),
        });
        events.push(TelemetryEvent {
            ts_ms: 10_200,
            kind: "screen".to_string(),
            values: vec![],
            value: None,
            state: Some("off".to_string()),
            flag: Some(false),
            extra: Map::new(),
        });

        let cfg = WindowConfig::new(5_000, 2_500).expect("valid cfg");
        let wins = extract_windows(&events, &cfg).expect("extract");
        assert!(!wins.is_empty());
        let first = &wins[0];
        assert!((first.features.accel_mag_mean - 9.8).abs() < 1e-6);
        assert!(first.features.accel_mag_std > 0.5);
        assert!((first.features.accel_mag_max - 10.5).abs() < 1e-6);
        assert!(first.features.accel_mag_zcr > 0.8);
        assert!((first.features.hr_mean - 74.0).abs() < 1e-6);
        assert_eq!(first.features.steps_count, 2);
        assert!((first.features.worn_ratio - 1.0).abs() < 1e-6);
        assert!((first.features.screen_on_ratio - 0.0).abs() < 1e-6);
        assert!(first.features.digital_absent);
    }
}
