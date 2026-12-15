use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

pub fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

pub fn new_uuid_v7() -> String {
    Uuid::now_v7().to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TypeCategory {
    Node,
    Edge,
}

impl TypeCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            TypeCategory::Node => "node",
            TypeCategory::Edge => "edge",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "node" => Some(TypeCategory::Node),
            "edge" => Some(TypeCategory::Edge),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub kind: String,
    pub space: String,
    pub owner: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted: bool,
    pub payload: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Edge {
    pub id: String,
    pub kind: String,
    pub src: String,
    pub dst: String,
    pub space: String,
    pub owner: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted: bool,
    pub payload: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypeRegistryEntry {
    pub kind: String,
    pub category: TypeCategory,
    pub version: i64,
    pub payload_schema: Value,
    pub constraints: Value,
    pub ui: Value,
    pub space: String,
    pub owner: String,
    pub updated_at: i64,
    pub deleted: bool,
}

/// Contiguous 24x7 TimeBlock payload.
/// `end_ms == None` indicates the currently active block.
/// Blocks must never be artificially split at 00:00:00 in storage.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TimeBlockPayload {
    pub start_ms: i64,
    pub end_ms: Option<i64>,
    pub activity_type: String,
    pub title: String,
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(default)]
    pub confidence: Option<f32>,
    #[serde(default)]
    pub evidence: Vec<String>,
}

fn default_source() -> String {
    "manual".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActivityTypePayload {
    pub name: String,
    pub color_hex: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub icon_path: Option<String>,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub context_group: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MicroLabelPayload {
    pub label: String,
    pub context: String,
    #[serde(default)]
    pub target_node_id: Option<String>,
    #[serde(default)]
    pub is_negative: bool,
    pub ts_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InferenceBand {
    Suppress,
    Propose,
    Assert,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InferencePayload {
    pub label: String,
    pub confidence: f32,
    pub evidence: Vec<String>,
    pub band: InferenceBand,
    pub model_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityClusterPayload {
    pub cluster_id: String,
    pub first_seen_ms: i64,
    pub last_seen_ms: i64,
    pub centroid: Vec<f64>,
    pub stability: f64,
    pub sample_windows: usize,
    pub version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DevicePresencePayload {
    pub device_id: String,
    pub device_name: String,
    pub device_kind: String,
    pub last_active_ms: i64,
    #[serde(default)]
    pub sync_addr: Option<String>,
    #[serde(default)]
    pub location_zone: Option<String>,
    #[serde(default)]
    pub ai_tier: Option<u16>,
    #[serde(default)]
    pub ai_role: Option<String>,
    #[serde(default)]
    pub ai_heartbeat_ms: Option<i64>,
    #[serde(default)]
    pub system_one_ready: Option<bool>,
    #[serde(default)]
    pub telemetry_context: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrrChange {
    pub table: String,
    pub pk: Vec<u8>,
    pub cid: String,
    pub val: Option<Value>,
    pub col_version: i64,
    pub db_version: i64,
    pub site_id: Vec<u8>,
    pub cl: i64,
    pub seq: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct DailyHealthSummaryPayload {
    pub date: String,
    #[serde(default)]
    pub steps: u64,
    #[serde(default)]
    pub distance_m: f64,
    #[serde(default)]
    pub active_kcal: f64,
    #[serde(default)]
    pub avg_hr_bpm: Option<f64>,
    #[serde(default)]
    pub min_hr_bpm: Option<f64>,
    #[serde(default)]
    pub max_hr_bpm: Option<f64>,
    #[serde(default)]
    pub hr_sample_count: u64,
    #[serde(default)]
    pub active_minutes: u64,
    #[serde(default)]
    pub last_step_counter: Option<u64>,
    #[serde(default)]
    pub last_step_counter_ts_ms: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct WorkoutSessionPayload {
    pub activity_type: String,
    pub title: String,
    pub start_ms: i64,
    pub end_ms: Option<i64>,
    #[serde(default)]
    pub steps: u64,
    #[serde(default)]
    pub distance_m: f64,
    #[serde(default)]
    pub calories_kcal: f64,
    #[serde(default)]
    pub avg_hr_bpm: Option<f64>,
    #[serde(default)]
    pub max_hr_bpm: Option<f64>,
    #[serde(default)]
    pub elevation_gain_m: f64,
    #[serde(default)]
    pub avg_pace_sec_per_km: Option<f64>,
    #[serde(default = "default_gps_source")]
    pub gps_source: String,
    #[serde(default)]
    pub static_zone_suppressed: Option<String>,
}

fn default_gps_source() -> String {
    "none".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RoutePoint {
    pub ts_ms: i64,
    pub lat: f64,
    pub lon: f64,
    #[serde(default)]
    pub ele_m: Option<f64>,
    #[serde(default)]
    pub hr_bpm: Option<f64>,
    #[serde(default)]
    pub speed_mps: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WorkoutRoutePayload {
    pub session_id: String,
    #[serde(default)]
    pub points: Vec<RoutePoint>,
}
