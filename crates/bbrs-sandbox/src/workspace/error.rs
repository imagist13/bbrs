use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum SandboxError {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("sandbox root already exists and is not empty: {0}")]
    RootNotEmpty(PathBuf),
    #[error("sandbox root must be outside the source workspace: {0}")]
    RootInsideSource(PathBuf),
    #[error("unsupported symlink in workspace: {0}")]
    UnsupportedSymlink(PathBuf),
    #[error("unsupported filesystem entry in workspace: {0}")]
    UnsupportedEntry(PathBuf),
    #[error("invalid sandbox metadata: {0}")]
    InvalidMetadata(String),
    #[error("source workspace changed after sandbox creation: {paths}")]
    SourceConflict { paths: String },
    #[error("candidate workspace has no changes")]
    EmptyDiff,
    #[error("requested path is not changed in this sandbox: {0}")]
    UnknownChange(String),
    #[error("requested path is not a safe workspace-relative path: {0}")]
    InvalidRelativePath(String),
    #[error("current workspace revision is not verified: {0}")]
    VerificationRequired(String),
    #[error("apply plan does not belong to this sandbox or is stale")]
    StaleApplyPlan,
    #[error("sandbox is not active")]
    NotActive,
    #[error("OS sandbox error: {0}")]
    OsSandbox(#[from] crate::SandboxError),
}

impl SandboxError {
    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}
