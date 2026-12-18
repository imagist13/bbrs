use std::io;
use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ContextMemoryError {
    #[error("failed to access context blob store {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("invalid context source key: {0}")]
    InvalidKey(String),
    #[error("context source {key} is {bytes} bytes; the limit is {limit} bytes")]
    SourceTooLarge { key: String, bytes: usize, limit: usize },
    #[error("duplicate context source key: {0}")]
    DuplicateKey(String),
    #[error("context blob not found: {0}")]
    MissingBlob(String),
    #[error("invalid context memory state: {0}")]
    InvalidState(String),
}

pub type ContextMemoryResult<T> = Result<T, ContextMemoryError>;
