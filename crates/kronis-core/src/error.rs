use thiserror::Error;

#[derive(Debug, Error)]
pub enum KronisError {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("validation error: {0}")]
    Validation(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("crsqlite extension error: {0}")]
    CrSqlite(String),
}

pub type Result<T> = std::result::Result<T, KronisError>;
