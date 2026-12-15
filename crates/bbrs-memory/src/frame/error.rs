use std::io;
use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum FrameError {
    #[error("failed to access frame store {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("invalid frame host at line {line}: {source}")]
    Json {
        line: usize,
        #[source]
        source: serde_json::Error,
    },
    #[error("invalid frame at line {line}: {reason}")]
    InvalidFrame { line: usize, reason: String },
    #[error("invalid frame draft: {0}")]
    InvalidDraft(String),
}

pub type Result<T> = std::result::Result<T, FrameError>;
