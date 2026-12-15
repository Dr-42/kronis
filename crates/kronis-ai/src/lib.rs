pub mod clustering;
pub mod decision;
pub mod error;
pub mod features;
pub mod fusion;
#[cfg(not(target_os = "android"))]
pub mod laya_native;
pub mod pattern;
pub mod scorer;
pub mod system_one;

pub use clustering::{
    cluster_windows, correlate_clusters_with_graph, rank_all_cluster_labels,
    rank_labels_for_cluster, standardize_vectors, ClusterAssignment, ClusterLabelScore,
    ClusteringResult, StandardizationParams,
};
pub use decision::{
    build_observable_context_text, map_laya_outputs, prepare_laya_prompts,
    resolve_laya_model_dir, select_distinct_choices,
};
#[cfg(not(target_os = "android"))]
pub use laya_native::NativeLayaEngine;
pub use error::{AiError, Result};
pub use features::{
    extract_windows, load_events_from_dir, load_events_from_jsonl, FeatureVector, FeatureWindow,
    TelemetryEvent, WindowConfig,
};
pub use fusion::{
    default_fusion_rules, fuse_evidence, fuse_evidence_with_rules, fuse_top, infer_motion_pattern,
    load_fusion_rules_from_dir, load_fusion_rules_from_str, save_fusion_rules_to_dir,
    ContextSignals, FusionCandidate, FusionRule, FusionRuleSet, MotionPattern,
};
pub use pattern::{
    circadian_band_for_ms, evaluate_pattern_snapshot, normalize_app_group,
    normalize_physical_vector, update_persistent_cluster, PatternMatchCandidate, PatternSnapshot,
    PersistentClusterMatch, PHYSICAL_CLUSTER_VERSION, PHYSICAL_DISTANCE_THRESHOLD,
};
pub use scorer::{
    classify_band, persist_feedback_to_db, DecisionScorer, FeedbackRecord, ASSERT_THRESHOLD,
    SUPPRESS_THRESHOLD,
};
pub use system_one::{
    build_system_one_request, load_choice_options, score_decision_candidates,
    score_decision_candidates_with_rules, DecisionBackendKind, PatternPriorDto,
    SystemOneChoiceOption, SystemOneChoiceScore, SystemOneDecisionRequest,
    SystemOneDecisionResponse, SystemOneStatePacket,
};
