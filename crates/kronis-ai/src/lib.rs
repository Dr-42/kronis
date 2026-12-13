pub mod clustering;
pub mod error;
pub mod features;
pub mod fusion;
pub mod scorer;

pub use clustering::{
    cluster_windows, correlate_clusters_with_graph, rank_all_cluster_labels,
    rank_labels_for_cluster, standardize_vectors, ClusterAssignment, ClusterLabelScore,
    ClusteringResult, StandardizationParams,
};
pub use error::{AiError, Result};
pub use features::{
    extract_windows, load_events_from_dir, load_events_from_jsonl, FeatureVector, FeatureWindow,
    TelemetryEvent, WindowConfig,
};
pub use fusion::{
    fuse_evidence, fuse_top, infer_motion_pattern, ContextSignals, FusionCandidate, MotionPattern,
};
pub use scorer::{
    classify_band, persist_feedback_to_db, DecisionScorer, FeedbackRecord, ASSERT_THRESHOLD,
    SUPPRESS_THRESHOLD,
};
