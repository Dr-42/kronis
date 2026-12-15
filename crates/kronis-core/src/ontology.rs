use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::types::{ActivityTypePayload, TypeCategory, TypeRegistryEntry};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MicroLabelSet {
    pub hospital: Vec<String>,
    pub home: Vec<String>,
    pub universal: Vec<String>,
}

pub fn default_micro_label_sets() -> MicroLabelSet {
    MicroLabelSet {
        hospital: [
            "clinical.rounds",
            "clinical.opd",
            "clinical.ot",
            "clinical.fnac",
            "clinical.microscopy",
            "clinical.teaching",
            "clinical.admin",
            "study.pathology",
            "break.rest",
            "commute",
        ]
        .into_iter()
        .map(str::to_string)
        .collect(),
        home: [
            "study.pathology",
            "study.anki",
            "reading.physical",
            "coding",
            "writing",
            "workout",
            "woodworking",
            "break.meal",
            "break.rest",
            "sleep",
        ]
        .into_iter()
        .map(str::to_string)
        .collect(),
        universal: ["Start", "Stop", "Interrupted", "Wrong label"]
            .into_iter()
            .map(str::to_string)
            .collect(),
    }
}

pub fn default_icon_for_activity(name: &str) -> &'static str {
    match name {
        "clinical.rounds" => "stethoscope",
        "clinical.opd" => "hospital-building",
        "clinical.ot" => "heart-pulse",
        "clinical.fnac" => "flask",
        "clinical.microscopy" => "microscope",
        "clinical.teaching" => "school",
        "clinical.admin" => "clipboard-check-outline",
        "clinical.documentation" => "file-document-outline",
        "study.pathology" => "flask",
        "study.exam" => "brain",
        "study.anki" => "notebook",
        "study.pdf" => "book-open-page-variant",
        "study.video" => "video",
        "study.recall" => "lightbulb-outline",
        "reading.physical" => "book-open-variant",
        "reading.digital" => "laptop",
        "reading.fiction" => "book-open-variant",
        "reading.reference" => "notebook",
        "coding" => "code-tags",
        "writing" => "file-document-outline",
        "email" => "email-outline",
        "meeting" => "account-group",
        "admin.general" => "briefcase",
        "admin.academic" => "school",
        "break.meal" => "food-apple",
        "break.rest" => "coffee",
        "break.walk" => "walk",
        "commute" => "car",
        "workout" => "dumbbell",
        "woodworking" => "hammer-wrench",
        "sleep" => "sleep",
        _ => "tag-outline",
    }
}

pub fn day_one_activity_types() -> Vec<ActivityTypePayload> {
    let entries = [
        ("clinical.rounds", "Rounds", "#ef4444", Some("clinical"), Some("hospital")),
        ("clinical.opd", "OPD", "#f97316", Some("clinical"), Some("hospital")),
        ("clinical.ot", "OT", "#dc2626", Some("clinical"), Some("hospital")),
        ("clinical.fnac", "FNAC", "#e11d48", Some("clinical"), Some("hospital")),
        ("clinical.microscopy", "Microscope", "#b0483d", Some("clinical"), Some("hospital")),
        ("clinical.teaching", "Teaching", "#fb7185", Some("clinical"), Some("hospital")),
        ("clinical.admin", "Clinical Admin", "#f59e0b", Some("clinical"), Some("hospital")),
        ("clinical.documentation", "Documentation", "#d97706", Some("clinical"), Some("hospital")),
        ("study.pathology", "Pathology Study", "#6c63ff", Some("study"), Some("home")),
        ("study.exam", "Exam Prep", "#818cf8", Some("study"), Some("home")),
        ("study.anki", "Anki", "#4f46e5", Some("study"), Some("home")),
        ("study.pdf", "PDF Reading", "#6366f1", Some("study"), Some("home")),
        ("study.video", "Lecture Video", "#8b5cf6", Some("study"), Some("home")),
        ("study.recall", "Active Recall", "#a855f7", Some("study"), Some("home")),
        ("reading.physical", "Physical Book", "#c084fc", Some("reading"), Some("home")),
        ("reading.digital", "Digital Reading", "#a78bfa", Some("reading"), Some("home")),
        ("reading.fiction", "Fiction", "#d946ef", Some("reading"), Some("home")),
        ("reading.reference", "Reference", "#9333ea", Some("reading"), Some("home")),
        ("coding", "Coding", "#22c55e", Some("craft"), Some("home")),
        ("writing", "Writing", "#10b981", Some("craft"), Some("home")),
        ("email", "Email", "#14b8a6", Some("admin"), None),
        ("meeting", "Meeting", "#06b6d4", Some("admin"), None),
        ("admin.general", "Admin", "#0ea5e9", Some("admin"), None),
        ("admin.academic", "Academic Admin", "#38bdf8", Some("admin"), None),
        ("break.meal", "Meal", "#eab308", Some("break"), None),
        ("break.rest", "Rest", "#84cc16", Some("break"), None),
        ("break.walk", "Walk", "#4ade80", Some("break"), None),
        ("commute", "Commute", "#64748b", Some("transit"), None),
        ("workout", "Workout", "#16a34a", Some("fitness"), Some("home")),
        ("woodworking", "Woodworking", "#b45309", Some("craft"), Some("home")),
        ("sleep", "Sleep", "#1e3a8a", Some("rest"), Some("home")),
        ("unknown", "Unknown", "#475569", None, None),
    ];

    entries
        .into_iter()
        .map(|(id, _label, color, parent, ctx)| ActivityTypePayload {
            name: id.to_string(),
            color_hex: color.to_string(),
            icon: Some(default_icon_for_activity(id).to_string()),
            icon_path: None,
            parent: parent.map(str::to_string),
            context_group: ctx.map(str::to_string),
        })
        .collect()
}

pub fn day_one_registry_entries(owner: &str, space: &str, ts_ms: i64) -> Vec<TypeRegistryEntry> {
    let node_kinds = [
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
        ("pathology.case", "#b0483d", "microscope", "Pathology Case", json!({"type": "object", "properties": {"title": {"type": "string"}, "organ": {"type": "string"}, "exam_relevance": {"type": "integer", "minimum": 0, "maximum": 5}}, "required": ["title"]})),
        ("exam.topic", "#6c63ff", "award", "Exam Topic", json!({"type": "object", "properties": {"title": {"type": "string"}}, "required": ["title"]})),
    ];

    let edge_kinds = [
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
        ("appears_in_exam", "appears in", "#7aa2f7"),
    ];

    let mut out = Vec::with_capacity(node_kinds.len() + edge_kinds.len());
    for (kind, color, icon, label, schema) in node_kinds {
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
    for (kind, verb, color) in edge_kinds {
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
    out
}
