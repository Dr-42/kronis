use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::types::{ActivityTypePayload, TypeCategory, TypeRegistryEntry};

const DEFAULT_STARTER_PACK_JSON: &str = include_str!("../presets/default_starter.json");
const WIZARD_PACKS_JSON: &str = include_str!("../presets/wizard_packs.json");
const ONTOLOGY_PACK_FILE: &str = "ontology_pack.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MicroLabelSet {
    #[serde(default)]
    pub hospital: Vec<String>,
    #[serde(default)]
    pub home: Vec<String>,
    #[serde(default)]
    pub universal: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ActivityPackEntry {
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExtraNodeKindSpec {
    pub kind: String,
    pub color: String,
    pub icon: String,
    pub label: String,
    #[serde(default)]
    pub payload_schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExtraEdgeKindSpec {
    pub kind: String,
    pub verb: String,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OntologyPack {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub activity_types: Vec<ActivityPackEntry>,
    pub micro_labels: MicroLabelSet,
    #[serde(default)]
    pub extra_node_kinds: Vec<ExtraNodeKindSpec>,
    #[serde(default)]
    pub extra_edge_kinds: Vec<ExtraEdgeKindSpec>,
}

pub fn load_default_starter_pack() -> OntologyPack {
    serde_json::from_str(DEFAULT_STARTER_PACK_JSON)
        .expect("embedded default_starter.json must be valid OntologyPack JSON")
}

pub fn load_wizard_packs() -> Vec<OntologyPack> {
    serde_json::from_str(WIZARD_PACKS_JSON)
        .expect("embedded wizard_packs.json must be valid OntologyPack array JSON")
}

pub fn parse_ontology_pack_json(raw: &str) -> std::result::Result<OntologyPack, serde_json::Error> {
    serde_json::from_str(raw)
}

pub fn load_ontology_pack_from_dir(data_dir: &Path) -> OntologyPack {
    let path = data_dir.join(ONTOLOGY_PACK_FILE);
    if let Ok(raw) = std::fs::read_to_string(path)
        && let Ok(pack) = parse_ontology_pack_json(&raw)
    {
        return pack;
    }
    load_default_starter_pack()
}

pub fn save_ontology_pack_to_dir(data_dir: &Path, pack: &OntologyPack) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let path = data_dir.join(ONTOLOGY_PACK_FILE);
    let tmp = data_dir.join(format!(".{ONTOLOGY_PACK_FILE}.tmp.{}", std::process::id()));
    let json = serde_json::to_string_pretty(pack).unwrap_or_else(|_| "{}".to_string());
    std::fs::write(&tmp, json)?;
    std::fs::rename(tmp, path)
}

pub fn default_micro_label_sets() -> MicroLabelSet {
    load_default_starter_pack().micro_labels
}

pub fn load_micro_label_sets_from_dir(data_dir: &Path) -> MicroLabelSet {
    load_ontology_pack_from_dir(data_dir).micro_labels
}

pub fn default_icon_for_activity(name: &str) -> &'static str {
    let lower = name.trim().to_ascii_lowercase();
    if lower.starts_with("coding") || lower.contains("code") || lower.contains("debug") {
        return "code-tags";
    }
    if lower.starts_with("writ") {
        return "file-document-outline";
    }
    if lower.starts_with("read") || lower.contains("pdf") || lower.contains("book") {
        return "book-open-page-variant";
    }
    if lower.starts_with("study") || lower.contains("exam") {
        return "school";
    }
    if lower.starts_with("focus") || lower.contains("research") {
        return "brain";
    }
    if lower.contains("meet") || lower.contains("conference") {
        return "account-group";
    }
    if lower.contains("email") || lower.contains("mail") {
        return "email-outline";
    }
    if lower.starts_with("admin") {
        return "briefcase";
    }
    if lower.contains("meal") || lower.contains("food") || lower.contains("lunch") || lower.contains("dinner") {
        return "food-apple";
    }
    if lower.contains("rest") || lower.contains("coffee") || lower.contains("break") {
        return "coffee";
    }
    if lower.contains("walk") {
        return "walk";
    }
    if lower.contains("commut") || lower.contains("drive") || lower.contains("transit") {
        return "car";
    }
    if lower.contains("workout") || lower.contains("run") || lower.contains("gym") {
        return "dumbbell";
    }
    if lower.contains("sleep") || lower.contains("nap") {
        return "sleep";
    }
    if lower.contains("chore") || lower.contains("home") {
        return "home-variant";
    }
    if lower.contains("microscop") || lower.contains("lab") {
        return "microscope";
    }
    if lower.starts_with("clinical") {
        return "stethoscope";
    }
    "tag-outline"
}

pub fn pack_activity_types(pack: &OntologyPack) -> Vec<ActivityTypePayload> {
    pack.activity_types
        .iter()
        .map(|entry| ActivityTypePayload {
            name: entry.name.clone(),
            color_hex: entry.color_hex.clone(),
            icon: entry
                .icon
                .clone()
                .or_else(|| Some(default_icon_for_activity(&entry.name).to_string())),
            icon_path: entry.icon_path.clone(),
            parent: entry.parent.clone(),
            context_group: entry.context_group.clone(),
        })
        .collect()
}

pub fn day_one_activity_types() -> Vec<ActivityTypePayload> {
    pack_activity_types(&load_default_starter_pack())
}

pub fn pack_registry_entries(
    pack: &OntologyPack,
    owner: &str,
    space: &str,
    ts_ms: i64,
) -> Vec<TypeRegistryEntry> {
    let base_node_kinds = [
        ("Person", "#6c63ff", "user", "Person", json!({"type": "object", "properties": {"handle": {"type": "string"}, "display_name": {"type": "string"}, "pubkey": {"type": "string"}}})),
        ("Device", "#06b6d4", "watch", "Device", json!({"type": "object", "properties": {"device_id": {"type": "string"}, "device_kind": {"type": "string"}, "pubkey_fingerprint": {"type": "string"}}})),
        ("DevicePresence", "#22d3ee", "radio", "Device Presence", json!({"type": "object", "properties": {"device_id": {"type": "string"}, "device_name": {"type": "string"}, "device_kind": {"type": "string"}, "last_active_ms": {"type": "integer"}}})),
        ("Space", "#22c55e", "share-2", "Space", json!({"type": "object", "properties": {"name": {"type": "string"}, "kind": {"type": "string"}}})),
        ("LocationZone", "#f59e0b", "map-pin", "Location Zone", json!({"type": "object", "properties": {"label": {"type": "string"}}})),
        ("ActivityType", "#8b5cf6", "tag", "Activity Type", json!({"type": "object", "properties": {"name": {"type": "string"}, "color_hex": {"type": "string"}}, "required": ["name", "color_hex"]})),
        ("TimeBlock", "#6366f1", "clock", "Time Block", json!({"type": "object", "properties": {"start_ms": {"type": "integer"}, "end_ms": {"type": ["integer", "null"]}, "activity_type": {"type": "string"}, "title": {"type": "string"}}, "required": ["start_ms", "activity_type", "title"]})),
        ("Task", "#ec4899", "check-square", "Task", json!({"type": "object", "properties": {"title": {"type": "string"}, "due": {"type": ["integer", "null"]}, "status": {"type": "string"}}, "required": ["title"]})),
        ("Context", "#14b8a6", "compass", "Context", json!({"type": "object", "properties": {"label": {"type": "string"}, "confidence": {"type": "number"}, "evidence": {"type": "array"}}})),
        ("Concept", "#a855f7", "cpu", "Concept", json!({"type": "object", "properties": {"title": {"type": "string"}, "body": {"type": "string"}}, "required": ["title"]})),
        ("Note", "#94a3b8", "file-text", "Note", json!({"type": "object", "properties": {"body": {"type": "string"}}})),
        ("Observation", "#38bdf8", "eye", "Observation", json!({"type": "object", "properties": {"body": {"type": "string"}}})),
        ("SensorSession", "#0ea5e9", "activity", "Sensor Session", json!({"type": "object"})),
        ("SensorWindow", "#0284c7", "bar-chart-2", "Sensor Window", json!({"type": "object"})),
        ("ActivityCluster", "#f97316", "layers", "Activity Cluster", json!({"type": "object"})),
        ("ActivityLabel", "#22c55e", "bookmark", "Activity Label", json!({"type": "object"})),
        ("ActivityInference", "#eab308", "zap", "Activity Inference", json!({"type": "object", "properties": {"label": {"type": "string"}, "confidence": {"type": "number"}, "evidence": {"type": "array"}}, "required": ["label", "confidence", "evidence"]})),
        ("MicroLabel", "#10b981", "mouse-pointer", "Micro Label", json!({"type": "object"})),
        ("PhysicalObject", "#d97706", "box", "Physical Object", json!({"type": "object"})),
        ("Tool", "#b45309", "tool", "Tool", json!({"type": "object"})),
        ("DailyHealthSummary", "#10b981", "heart", "Daily Health", json!({"type": "object"})),
        ("WorkoutSession", "#16a34a", "activity", "Workout Session", json!({"type": "object"})),
        ("WorkoutRoute", "#0ea5e9", "map", "Workout Route", json!({"type": "object"})),
    ];

    let base_edge_kinds = [
        ("owns", "owns", "#6c63ff"),
        ("belongs_to", "belongs to", "#64748b"),
        ("member_of", "member of", "#22c55e"),
        ("observed_by", "observed by", "#06b6d4"),
        ("at_location", "at location", "#f59e0b"),
        ("uses_tool", "uses tool", "#d97706"),
        ("during", "during", "#8b5cf6"),
        ("precedes", "precedes", "#38bdf8"),
        ("overlaps", "overlaps", "#6366f1"),
        ("caused_by", "caused by", "#ef4444"),
        ("related_to", "related to", "#94a3b8"),
        ("currently_focused_on", "focused on", "#ec4899"),
        ("labeled_as", "labeled as", "#10b981"),
        ("inferred_from", "inferred from", "#eab308"),
        ("correlates_with", "correlates with", "#f97316"),
        ("named_by", "named by", "#14b8a6"),
        ("shared_with", "shared with", "#22c55e"),
        ("tracks_workout", "tracks workout", "#16a34a"),
        ("route_of", "route of", "#0ea5e9"),
    ];

    let mut out = Vec::with_capacity(
        base_node_kinds.len()
            + pack.extra_node_kinds.len()
            + base_edge_kinds.len()
            + pack.extra_edge_kinds.len(),
    );
    for (kind, color, icon, label, schema) in base_node_kinds {
        out.push(TypeRegistryEntry {
            kind: kind.to_string(),
            category: TypeCategory::Node,
            version: 1,
            payload_schema: schema,
            constraints: json!({}),
            ui: json!({ "color": color, "icon": icon, "label": label }),
            space: space.to_string(),
            owner: owner.to_string(),
            updated_at: ts_ms,
            deleted: false,
        });
    }
    for spec in &pack.extra_node_kinds {
        out.push(TypeRegistryEntry {
            kind: spec.kind.clone(),
            category: TypeCategory::Node,
            version: 1,
            payload_schema: if spec.payload_schema.is_null() {
                json!({ "type": "object" })
            } else {
                spec.payload_schema.clone()
            },
            constraints: json!({}),
            ui: json!({ "color": spec.color, "icon": spec.icon, "label": spec.label }),
            space: space.to_string(),
            owner: owner.to_string(),
            updated_at: ts_ms,
            deleted: false,
        });
    }
    for (kind, verb, color) in base_edge_kinds {
        out.push(TypeRegistryEntry {
            kind: kind.to_string(),
            category: TypeCategory::Edge,
            version: 1,
            payload_schema: json!({ "type": "object" }),
            constraints: json!({}),
            ui: json!({ "verb": verb, "color": color }),
            space: space.to_string(),
            owner: owner.to_string(),
            updated_at: ts_ms,
            deleted: false,
        });
    }
    for spec in &pack.extra_edge_kinds {
        out.push(TypeRegistryEntry {
            kind: spec.kind.clone(),
            category: TypeCategory::Edge,
            version: 1,
            payload_schema: json!({ "type": "object" }),
            constraints: json!({}),
            ui: json!({ "verb": spec.verb, "color": spec.color }),
            space: space.to_string(),
            owner: owner.to_string(),
            updated_at: ts_ms,
            deleted: false,
        });
    }
    out
}

pub fn day_one_registry_entries(owner: &str, space: &str, ts_ms: i64) -> Vec<TypeRegistryEntry> {
    pack_registry_entries(&load_default_starter_pack(), owner, space, ts_ms)
}
