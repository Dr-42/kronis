use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::{BufRead, BufReader, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use chrono::{Local, NaiveDate, TimeZone, Timelike};
use kronis_core::{
    timeblocks::TimeBlockRecord,
    types::{now_ms, DailyHealthSummaryPayload, Node, WorkoutRoutePayload, WorkoutSessionPayload},
    KronisDb,
};
use serde::{Deserialize, Serialize};

const BUCKET_MS: i64 = 900_000; // 15-minute rollups

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PhysioBucket {
    pub hr_sum: f64,
    pub hr_count: u64,
    pub hr_min: f64,
    pub hr_max: f64,
    pub zone_counts: [u64; 5],
    pub steps_delta: u64,
    pub motion_sum: f64,
    pub motion_count: u64,
    pub battery_sum: f64,
    pub battery_count: u64,
    pub worn_yes: u64,
    pub worn_total: u64,
    pub total_events: u64,
}

impl PhysioBucket {
    fn record_hr(&mut self, bpm: f64) {
        if !(30.0..=230.0).contains(&bpm) {
            return;
        }
        self.hr_sum += bpm;
        if self.hr_count == 0 {
            self.hr_min = bpm;
            self.hr_max = bpm;
        } else {
            self.hr_min = self.hr_min.min(bpm);
            self.hr_max = self.hr_max.max(bpm);
        }
        self.hr_count += 1;
        let z = if bpm < 60.0 {
            0
        } else if bpm < 100.0 {
            1
        } else if bpm < 130.0 {
            2
        } else if bpm < 160.0 {
            3
        } else {
            4
        };
        self.zone_counts[z] += 1;
    }

    fn merge_from(&mut self, other: &PhysioBucket) {
        self.hr_sum += other.hr_sum;
        if other.hr_count > 0 {
            if self.hr_count == 0 {
                self.hr_min = other.hr_min;
                self.hr_max = other.hr_max;
            } else {
                self.hr_min = self.hr_min.min(other.hr_min);
                self.hr_max = self.hr_max.max(other.hr_max);
            }
        }
        self.hr_count += other.hr_count;
        for (dst, src) in self.zone_counts.iter_mut().zip(other.zone_counts.iter()) {
            *dst += *src;
        }
        self.steps_delta += other.steps_delta;
        self.motion_sum += other.motion_sum;
        self.motion_count += other.motion_count;
        self.battery_sum += other.battery_sum;
        self.battery_count += other.battery_count;
        self.worn_yes += other.worn_yes;
        self.worn_total += other.worn_total;
        self.total_events += other.total_events;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthRollupPayload {
    pub date: String,
    pub device_id: String,
    pub total_events: u64,
    #[serde(default)]
    pub buckets: BTreeMap<i64, PhysioBucket>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct HealthTelemetryCache {
    offsets: HashMap<String, u64>,
    last_step_counter: Option<u64>,
    buckets: BTreeMap<i64, PhysioBucket>,
}

#[derive(Debug, Deserialize)]
struct FastBatch {
    schema: u32,
    #[serde(default)]
    sent_at_ms: Option<i64>,
    #[serde(default)]
    samples: Vec<FastSample>,
    #[serde(default)]
    events: Vec<FastEvent>,
}

#[derive(Debug, Deserialize)]
struct FastSample {
    ts_ms: i64,
    #[serde(default)]
    gx: Option<f64>,
    #[serde(default)]
    gy: Option<f64>,
    #[serde(default)]
    gz: Option<f64>,
    #[serde(default)]
    hr: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct FastEvent {
    ts_ms: i64,
    #[serde(alias = "type")]
    kind: String,
    #[serde(default)]
    values: Vec<f64>,
    #[serde(default)]
    value: Option<f64>,
    #[serde(default)]
    pct: Option<f64>,
    #[serde(default)]
    flag: Option<bool>,
    #[serde(default)]
    state: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HrSeriesPointDto {
    pub ts_ms: i64,
    pub label: String,
    pub avg_bpm: f64,
    pub min_bpm: f64,
    pub max_bpm: f64,
    pub samples: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HrZoneDto {
    pub key: String,
    pub label: String,
    pub range: String,
    pub color: String,
    pub count: u64,
    pub percentage: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CircadianHourDto {
    pub hour: u32,
    pub label: String,
    pub avg_hr_bpm: Option<f64>,
    pub hr_samples: u64,
    pub steps_est: u64,
    pub motion_intensity: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityPhysiologyDto {
    pub activity_type: String,
    pub duration_ms: i64,
    pub avg_hr_bpm: Option<f64>,
    pub min_hr_bpm: Option<f64>,
    pub max_hr_bpm: Option<f64>,
    pub hr_samples: u64,
    pub steps_est: u64,
    pub avg_motion: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthPhysioSummaryDto {
    pub hr_samples_total: u64,
    pub mean_hr_bpm: Option<f64>,
    pub resting_hr_p10: Option<f64>,
    pub min_hr_bpm: Option<f64>,
    pub max_hr_bpm: Option<f64>,
    pub avg_battery_pct: Option<f64>,
    pub worn_pct: Option<f64>,
    pub steps_from_telemetry: u64,
    pub telemetry_events_scanned: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthTelemetrySeriesDto {
    pub start_ms: i64,
    pub end_ms: i64,
    pub hr_series: Vec<HrSeriesPointDto>,
    pub hr_zones: Vec<HrZoneDto>,
    pub hourly_circadian: Vec<CircadianHourDto>,
    pub activity_physiology: Vec<ActivityPhysiologyDto>,
    pub summary: HealthPhysioSummaryDto,
}

fn collect_jsonl_files(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_jsonl_files(&p, out, depth + 1);
        } else if meta.is_file() && p.extension().and_then(|s| s.to_str()) == Some("jsonl") {
            out.push(p);
        }
    }
}

fn bucket_key(ts_ms: i64) -> i64 {
    ts_ms.div_euclid(BUCKET_MS) * BUCKET_MS
}

fn load_and_update_cache(data_dir: &Path) -> HealthTelemetryCache {
    let cache_path = data_dir.join("health_telemetry_cache.json");
    let mut cache: HealthTelemetryCache = std::fs::read_to_string(&cache_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    let telemetry_root = data_dir.join("telemetry");
    if !telemetry_root.exists() {
        return cache;
    }

    let mut files = Vec::new();
    collect_jsonl_files(&telemetry_root, &mut files, 0);
    files.sort();

    let mut dirty = false;
    for path in files {
        let path_key = path.to_string_lossy().to_string();
        let prev_offset = cache.offsets.get(&path_key).copied().unwrap_or(0);
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || meta.len() <= prev_offset {
            continue;
        }
        let Ok(mut file) = File::open(&path) else {
            continue;
        };
        if file.seek(SeekFrom::Start(prev_offset)).is_err() {
            continue;
        }

        let mut reader = BufReader::new(file);
        let mut cursor = prev_offset;
        let mut line = String::new();
        loop {
            use std::io::Read as _;
            line.clear();
            let Ok(n) = (&mut reader).take(1_048_576).read_line(&mut line) else {
                break;
            };
            if n == 0 {
                break;
            }
            cursor += n as u64;
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.len() >= 1_048_500 {
                continue;
            }
            let Ok(batch) = serde_json::from_str::<FastBatch>(trimmed) else {
                continue;
            };
            dirty = true;
            let fallback_ts = batch.sent_at_ms.unwrap_or(0);

            if batch.schema == 1 {
                for s in batch.samples {
                    let ts = if s.ts_ms > 0 { s.ts_ms } else { fallback_ts };
                    if ts <= 0 {
                        continue;
                    }
                    let b = cache.buckets.entry(bucket_key(ts)).or_default();
                    b.total_events += 1;
                    if let Some(hr) = s.hr {
                        b.record_hr(hr);
                    }
                    if let (Some(gx), Some(gy), Some(gz)) = (s.gx, s.gy, s.gz) {
                        let mag = (gx * gx + gy * gy + gz * gz).sqrt();
                        b.motion_sum += mag;
                        b.motion_count += 1;
                    }
                }
            } else {
                for ev in batch.events {
                    let ts = if ev.ts_ms > 0 { ev.ts_ms } else { fallback_ts };
                    if ts <= 0 {
                        continue;
                    }
                    let b = cache.buckets.entry(bucket_key(ts)).or_default();
                    b.total_events += 1;
                    match ev.kind.as_str() {
                        "heart_rate" | "hr" => {
                            if let Some(bpm) = ev.value.or_else(|| ev.values.first().copied()) {
                                b.record_hr(bpm);
                            }
                        }
                        "steps" => {
                            if let Some(val) = ev.value.or_else(|| ev.values.first().copied())
                                && val >= 0.0
                            {
                                let sc = val.round() as u64;
                                if let Some(prev) = cache.last_step_counter
                                    && sc >= prev
                                    && sc - prev <= 10_000
                                {
                                    b.steps_delta += sc - prev;
                                }
                                cache.last_step_counter = Some(sc);
                            }
                        }
                        "step" => {
                            b.steps_delta += 1;
                        }
                        "gyro" => {
                            if ev.values.len() >= 3 {
                                let (x, y, z) = (ev.values[0], ev.values[1], ev.values[2]);
                                b.motion_sum += (x * x + y * y + z * z).sqrt();
                                b.motion_count += 1;
                            }
                        }
                        "accel" => {
                            if ev.values.len() >= 3 {
                                let (x, y, z) = (ev.values[0], ev.values[1], ev.values[2]);
                                let dyn_mag = ((x * x + y * y + z * z).sqrt() - 9.81).abs();
                                b.motion_sum += dyn_mag;
                                b.motion_count += 1;
                            }
                        }
                        "battery" => {
                            if let Some(pct) = ev.pct.or(ev.value).filter(|p| (0.0..=100.0).contains(p)) {
                                b.battery_sum += pct;
                                b.battery_count += 1;
                            }
                        }
                        "offbody" => {
                            let worn = if let Some(f) = ev.flag {
                                Some(!f)
                            } else if let Some(v) = ev.value.or_else(|| ev.values.first().copied()) {
                                Some(v == 0.0)
                            } else {
                                match ev.state.as_deref() {
                                    Some("onbody" | "worn") => Some(true),
                                    Some("offbody") => Some(false),
                                    _ => None,
                                }
                            };
                            if let Some(w) = worn {
                                b.worn_total += 1;
                                if w {
                                    b.worn_yes += 1;
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        cache.offsets.insert(path_key, cursor);
    }

    if dirty
        && let Ok(json) = serde_json::to_string(&cache)
    {
        let _ = kronis_sync::write_private_file(&cache_path, json.as_bytes());
    }
    cache
}

pub fn upsert_local_health_rollups(
    db: &KronisDb,
    data_dir: &Path,
    owner: &str,
    space: &str,
    local_device_id: &str,
) -> usize {
    let cache = load_and_update_cache(data_dir);
    let mut by_date: BTreeMap<String, BTreeMap<i64, PhysioBucket>> = BTreeMap::new();
    for (ts_ms, bucket) in &cache.buckets {
        if bucket.hr_count == 0
            && bucket.steps_delta == 0
            && bucket.motion_count == 0
            && bucket.worn_total == 0
        {
            continue;
        }
        let Some(dt) = Local.timestamp_millis_opt(*ts_ms).single() else {
            continue;
        };
        let date = dt.date_naive().format("%Y-%m-%d").to_string();
        by_date
            .entry(date)
            .or_default()
            .insert(*ts_ms, bucket.clone());
    }

    let mut written = 0usize;
    let now = now_ms();
    for (date, buckets) in by_date {
        let total_events: u64 = buckets.values().map(|b| b.total_events + b.hr_count).sum();
        let id = format!("hroll:{space}:{local_device_id}:{date}");
        if let Ok(Some(existing)) = db.get_node(&id)
            && let Ok(parsed) = serde_json::from_value::<HealthRollupPayload>(existing.payload)
            && parsed.total_events == total_events
            && parsed.buckets.len() == buckets.len()
        {
            continue;
        }
        let payload = HealthRollupPayload {
            date,
            device_id: local_device_id.to_string(),
            total_events,
            buckets,
        };
        let Ok(payload_val) = serde_json::to_value(&payload) else {
            continue;
        };
        let created_at = db
            .get_node(&id)
            .ok()
            .flatten()
            .map(|n| n.created_at)
            .unwrap_or(now);
        let node = Node {
            id,
            kind: "HealthTelemetryRollup".to_string(),
            space: space.to_string(),
            owner: owner.to_string(),
            created_at,
            updated_at: now,
            deleted: false,
            payload: payload_val,
        };
        if db.upsert_node(&node).is_ok() {
            written += 1;
        }
    }
    written
}

pub struct CrdtHealthInputs {
    pub route_hr_points: Vec<(i64, f64)>,
    pub synced_buckets: BTreeMap<i64, PhysioBucket>,
    pub daily_summaries: Vec<DailyHealthSummaryPayload>,
    pub workout_sessions: Vec<WorkoutSessionPayload>,
}

pub fn extract_crdt_health_inputs(
    db: &KronisDb,
    space: &str,
    local_device_id: &str,
    start_ms: i64,
    end_ms: i64,
) -> CrdtHealthInputs {
    let route_hr_points = extract_route_hr_points(db, space, start_ms, end_ms);
    let mut synced_buckets: BTreeMap<i64, PhysioBucket> = BTreeMap::new();
    let mut daily_summaries: Vec<DailyHealthSummaryPayload> = Vec::new();
    let mut workout_sessions: Vec<WorkoutSessionPayload> = Vec::new();

    if let Ok(rollup_nodes) = db.list_nodes_by_kind("HealthTelemetryRollup", space) {
        let mut by_dev_bucket: HashMap<(i64, String), PhysioBucket> = HashMap::new();
        for n in rollup_nodes {
            if let Ok(rp) = serde_json::from_value::<HealthRollupPayload>(n.payload) {
                if rp.device_id == local_device_id {
                    continue;
                }
                for (ts_ms, b) in rp.buckets {
                    if ts_ms + BUCKET_MS < start_ms || ts_ms > end_ms {
                        continue;
                    }
                    by_dev_bucket
                        .entry((ts_ms, rp.device_id.clone()))
                        .and_modify(|prev| {
                            if b.total_events > prev.total_events || b.hr_count > prev.hr_count {
                                *prev = b.clone();
                            }
                        })
                        .or_insert(b);
                }
            }
        }
        for ((ts_ms, _), b) in by_dev_bucket {
            synced_buckets.entry(ts_ms).or_default().merge_from(&b);
        }
    }

    if let Ok(daily_nodes) = db.list_nodes_by_kind("DailyHealthSummary", space) {
        for n in daily_nodes {
            if let Ok(p) = serde_json::from_value::<DailyHealthSummaryPayload>(n.payload) {
                daily_summaries.push(p);
            }
        }
    }

    if let Ok(wk_nodes) = db.list_nodes_by_kind("WorkoutSession", space) {
        for n in wk_nodes {
            if let Ok(w) = serde_json::from_value::<WorkoutSessionPayload>(n.payload) {
                let w_end = w.end_ms.unwrap_or(end_ms);
                if w_end >= start_ms && w.start_ms <= end_ms {
                    workout_sessions.push(w);
                }
            }
        }
    }

    CrdtHealthInputs {
        route_hr_points,
        synced_buckets,
        daily_summaries,
        workout_sessions,
    }
}

pub fn extract_route_hr_points(
    db: &KronisDb,
    space: &str,
    start_ms: i64,
    end_ms: i64,
) -> Vec<(i64, f64)> {
    let mut pts = Vec::new();
    if let Ok(route_nodes) = db.list_nodes_by_kind("WorkoutRoute", space) {
        for n in route_nodes {
            if let Ok(rp) = serde_json::from_value::<WorkoutRoutePayload>(n.payload) {
                for pt in rp.points {
                    if pt.ts_ms >= start_ms
                        && pt.ts_ms <= end_ms
                        && let Some(bpm) = pt.hr_bpm
                    {
                        pts.push((pt.ts_ms, bpm));
                    }
                }
            }
        }
    }
    pts
}

pub fn build_health_telemetry_series_from_data(
    data_dir: &Path,
    crdt_inputs: CrdtHealthInputs,
    blocks: Vec<TimeBlockRecord>,
    start_ms: i64,
    end_ms: i64,
) -> Result<HealthTelemetrySeriesDto, String> {
    let mut cache = load_and_update_cache(data_dir);

    for (ts_ms, synced_bucket) in crdt_inputs.synced_buckets {
        cache
            .buckets
            .entry(ts_ms)
            .or_default()
            .merge_from(&synced_bucket);
    }

    for (ts_ms, bpm) in crdt_inputs.route_hr_points {
        let key = bucket_key(ts_ms);
        let b = cache.buckets.entry(key).or_default();
        if b.hr_count == 0 {
            b.record_hr(bpm);
        }
    }

    // Fallback for WorkoutSessions that have HR summary without granular route/telemetry points
    for w in crdt_inputs.workout_sessions {
        if let Some(avg) = w.avg_hr_bpm.filter(|v| (30.0..=230.0).contains(v)) {
            let mid = ((w.start_ms + w.end_ms.unwrap_or(w.start_ms)) / 2).clamp(start_ms, end_ms);
            let key = bucket_key(mid);
            let b = cache.buckets.entry(key).or_default();
            if b.hr_count == 0 {
                b.record_hr(avg);
                if let Some(mx) = w.max_hr_bpm.filter(|v| (30.0..=230.0).contains(v)) {
                    b.hr_max = b.hr_max.max(mx);
                }
            }
        }
    }

    // Fallback for synced DailyHealthSummary nodes when no continuous bucket HR exists on that date
    for day in crdt_inputs.daily_summaries {
        let Some(avg_bpm) = day.avg_hr_bpm.filter(|v| (30.0..=230.0).contains(v)) else {
            continue;
        };
        let Ok(parsed_date) = NaiveDate::parse_from_str(&day.date, "%Y-%m-%d") else {
            continue;
        };
        let Some(day_start_dt) = parsed_date
            .and_hms_opt(0, 0, 0)
            .and_then(|ndt| Local.from_local_datetime(&ndt).single())
        else {
            continue;
        };
        let day_start_ms = day_start_dt.timestamp_millis();
        let day_end_ms = day_start_ms + 86_400_000;
        if day_end_ms < start_ms || day_start_ms > end_ms {
            continue;
        }
        let has_hr_for_day = cache
            .buckets
            .range(bucket_key(day_start_ms)..=bucket_key(day_end_ms))
            .any(|(ts, b)| *ts >= day_start_ms && *ts < day_end_ms && b.hr_count > 0);
        if has_hr_for_day {
            continue;
        }
        let anchor_ms = (day_start_ms + 43_200_000).clamp(start_ms, end_ms);
        let key = bucket_key(anchor_ms);
        let b = cache.buckets.entry(key).or_default();
        b.record_hr(avg_bpm);
        if let Some(min_bpm) = day.min_hr_bpm.filter(|v| (30.0..=230.0).contains(v)) {
            b.hr_min = b.hr_min.min(min_bpm);
        }
        if let Some(max_bpm) = day.max_hr_bpm.filter(|v| (30.0..=230.0).contains(v)) {
            b.hr_max = b.hr_max.max(max_bpm);
        }
    }

    let span_ms = (end_ms - start_ms).max(1);
    let chart_step_ms = if span_ms <= 48 * 3_600_000 {
        900_000 // 15 min
    } else if span_ms <= 10 * 86_400_000 {
        3_600_000 // 1 hour
    } else {
        14_400_000 // 4 hours
    };

    let mut chart_bins: BTreeMap<i64, PhysioBucket> = BTreeMap::new();
    let mut zone_totals = [0u64; 5];
    let mut circadian: Vec<PhysioBucket> = (0..24).map(|_| PhysioBucket::default()).collect();
    let mut overall = PhysioBucket::default();
    let mut bucket_hr_means: Vec<f64> = Vec::new();

    let range_start_key = bucket_key(start_ms);
    let range_end_key = bucket_key(end_ms);
    let mut in_range_buckets: Vec<(i64, PhysioBucket)> = Vec::new();

    for (&ts, b) in cache.buckets.range(range_start_key..=range_end_key) {
        if ts + BUCKET_MS <= start_ms || ts > end_ms {
            continue;
        }
        overall.merge_from(b);
        for (dst, src) in zone_totals.iter_mut().zip(b.zone_counts.iter()) {
            *dst += *src;
        }
        if b.hr_count > 0 {
            bucket_hr_means.push(b.hr_sum / b.hr_count as f64);
        }
        let bin_key = ts.div_euclid(chart_step_ms) * chart_step_ms;
        chart_bins.entry(bin_key).or_default().merge_from(b);

        if let Some(dt) = Local.timestamp_millis_opt(ts).single() {
            let hr_idx = dt.hour() as usize;
            if hr_idx < 24 {
                circadian[hr_idx].merge_from(b);
            }
        }
        in_range_buckets.push((ts, b.clone()));
    }

    let hr_series: Vec<HrSeriesPointDto> = chart_bins
        .into_iter()
        .filter(|(_, b)| b.hr_count > 0)
        .map(|(ts, b)| {
            let label = Local
                .timestamp_millis_opt(ts)
                .single()
                .map(|dt| {
                    if span_ms <= 48 * 3_600_000 {
                        dt.format("%H:%M").to_string()
                    } else {
                        dt.format("%m-%d %H:%M").to_string()
                    }
                })
                .unwrap_or_else(|| ts.to_string());
            HrSeriesPointDto {
                ts_ms: ts,
                label,
                avg_bpm: (b.hr_sum / b.hr_count as f64 * 10.0).round() / 10.0,
                min_bpm: b.hr_min,
                max_bpm: b.hr_max,
                samples: b.hr_count,
            }
        })
        .collect();

    let zone_meta = [
        ("rest", "Rest", "< 60 bpm", "#38bdf8"),
        ("light", "Light", "60–99 bpm", "#22c55e"),
        ("moderate", "Moderate", "100–129 bpm", "#f59e0b"),
        ("vigorous", "Vigorous", "130–159 bpm", "#f97316"),
        ("peak", "Peak", "160+ bpm", "#ef4444"),
    ];
    let total_zone_samples: u64 = zone_totals.iter().sum();
    let hr_zones: Vec<HrZoneDto> = zone_meta
        .iter()
        .enumerate()
        .map(|(idx, (key, label, range, color))| {
            let count = zone_totals[idx];
            let percentage = if total_zone_samples > 0 {
                count as f64 / total_zone_samples as f64
            } else {
                0.0
            };
            HrZoneDto {
                key: (*key).to_string(),
                label: (*label).to_string(),
                range: (*range).to_string(),
                color: (*color).to_string(),
                count,
                percentage,
            }
        })
        .collect();

    let hourly_circadian: Vec<CircadianHourDto> = circadian
        .into_iter()
        .enumerate()
        .map(|(h, b)| CircadianHourDto {
            hour: h as u32,
            label: format!("{h:02}h"),
            avg_hr_bpm: (b.hr_count > 0).then(|| (b.hr_sum / b.hr_count as f64 * 10.0).round() / 10.0),
            hr_samples: b.hr_count,
            steps_est: b.steps_delta,
            motion_intensity: if b.motion_count > 0 {
                (b.motion_sum / b.motion_count as f64 * 100.0).round() / 100.0
            } else {
                0.0
            },
        })
        .collect();

    // Correlate TimeBlocks in [start_ms, end_ms] with 15-min physiological buckets
    let mut act_dur: HashMap<String, i64> = HashMap::new();
    let mut act_phys: HashMap<String, PhysioBucket> = HashMap::new();

    for b in &blocks {
        let s = b.payload.start_ms.max(start_ms);
        let e = b.payload.end_ms.unwrap_or(end_ms).min(end_ms);
        if e > s {
            *act_dur.entry(b.payload.activity_type.clone()).or_insert(0) += e - s;
        }
    }

    for (ts, pb) in &in_range_buckets {
        let mid = ts + BUCKET_MS / 2;
        if let Some(tb) = blocks.iter().find(|b| {
            let bs = b.payload.start_ms;
            let be = b.payload.end_ms.unwrap_or(end_ms);
            mid >= bs && mid <= be
        }) {
            act_phys
                .entry(tb.payload.activity_type.clone())
                .or_default()
                .merge_from(pb);
        }
    }

    let mut activity_physiology: Vec<ActivityPhysiologyDto> = act_dur
        .into_iter()
        .map(|(activity_type, duration_ms)| {
            let pb = act_phys.get(&activity_type);
            ActivityPhysiologyDto {
                activity_type,
                duration_ms,
                avg_hr_bpm: pb
                    .filter(|x| x.hr_count > 0)
                    .map(|x| (x.hr_sum / x.hr_count as f64 * 10.0).round() / 10.0),
                min_hr_bpm: pb.filter(|x| x.hr_count > 0).map(|x| x.hr_min),
                max_hr_bpm: pb.filter(|x| x.hr_count > 0).map(|x| x.hr_max),
                hr_samples: pb.map(|x| x.hr_count).unwrap_or(0),
                steps_est: pb.map(|x| x.steps_delta).unwrap_or(0),
                avg_motion: pb
                    .filter(|x| x.motion_count > 0)
                    .map(|x| (x.motion_sum / x.motion_count as f64 * 100.0).round() / 100.0),
            }
        })
        .collect();
    activity_physiology.sort_by_key(|a| std::cmp::Reverse(a.duration_ms));

    bucket_hr_means.sort_by(|a, b| a.total_cmp(b));
    let resting_hr_p10 = if !bucket_hr_means.is_empty() {
        let idx = ((bucket_hr_means.len() - 1) as f64 * 0.10).round() as usize;
        Some((bucket_hr_means[idx] * 10.0).round() / 10.0)
    } else {
        None
    };

    let summary = HealthPhysioSummaryDto {
        hr_samples_total: overall.hr_count,
        mean_hr_bpm: (overall.hr_count > 0)
            .then(|| (overall.hr_sum / overall.hr_count as f64 * 10.0).round() / 10.0),
        resting_hr_p10,
        min_hr_bpm: (overall.hr_count > 0).then_some(overall.hr_min),
        max_hr_bpm: (overall.hr_count > 0).then_some(overall.hr_max),
        avg_battery_pct: (overall.battery_count > 0)
            .then(|| (overall.battery_sum / overall.battery_count as f64).round()),
        worn_pct: (overall.worn_total > 0)
            .then(|| ((overall.worn_yes as f64 / overall.worn_total as f64) * 1000.0).round() / 10.0),
        steps_from_telemetry: overall.steps_delta,
        telemetry_events_scanned: overall.total_events,
    };

    Ok(HealthTelemetrySeriesDto {
        start_ms,
        end_ms,
        hr_series,
        hr_zones,
        hourly_circadian,
        activity_physiology,
        summary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn merges_crdt_rollup_and_daily_summary_hr_fallback() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("kronis_hr_ana_{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();

        let db = KronisDb::open(&dir.join("kronis.db")).unwrap();
        let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
        let now = now_ms();
        db.record_health_metrics("dr42", "private", &today, Some(1200), 0, &[68.0, 92.0], false, 70.0, now)
            .unwrap();

        let start = now - 86_400_000;
        let end = now + 3_600_000;
        let inputs = extract_crdt_health_inputs(&db, "private", "local-dev", start, end);
        let dto = build_health_telemetry_series_from_data(&dir, inputs, vec![], start, end)
            .expect("build telemetry series");
        assert!(dto.summary.hr_samples_total >= 1);
        assert!(dto.summary.mean_hr_bpm.is_some());
        assert!(!dto.hr_series.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
