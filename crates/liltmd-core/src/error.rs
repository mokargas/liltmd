use std::path::PathBuf;

/// Errors produced by the document engine and persistence layer.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("edit range {start}..{end} is out of bounds (document length {len})")]
    OutOfBounds {
        start: usize,
        end: usize,
        len: usize,
    },
    #[error("edit range {start}..{end} is not on UTF-8 character boundaries")]
    NotCharBoundary { start: usize, end: usize },
    #[error("transaction edits overlap or are not sorted ({first}..{second})")]
    OverlappingEdits { first: usize, second: usize },
    #[error("invalid transaction: {0}")]
    InvalidTransaction(String),
    #[error("i/o error on {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to decode file {path}: {message}")]
    Decode { path: PathBuf, message: String },
    #[error("The file changed on disk. Save a copy, or cancel and choose Keep mine before saving again.")]
    SaveConflict(crate::document::DiskStamp),
    #[error("recovery store error: {0}")]
    Recovery(String),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, CoreError>;
