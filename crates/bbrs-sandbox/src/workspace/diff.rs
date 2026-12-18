use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use similar::TextDiff;

use super::error::SandboxError;
use super::manifest::{FileFingerprint, WorkspaceManifest, relative_path};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Created,
    Modified,
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    pub path: String,
    pub kind: ChangeKind,
    pub before: Option<FileFingerprint>,
    pub after: Option<FileFingerprint>,
    pub patch: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceDiff {
    pub changes: Vec<FileChange>,
    pub patch: String,
    pub digest: String,
}

impl WorkspaceDiff {
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    pub(crate) fn compute(
        baseline_root: &Path,
        workspace_root: &Path,
        baseline: &WorkspaceManifest,
        current: &WorkspaceManifest,
    ) -> Result<Self, SandboxError> {
        let delta = baseline.diff(current);
        let mut changes = Vec::new();
        for path in delta.created {
            let patch = build_patch(&path, None, Some(&relative_path(workspace_root, &path)))?;
            changes.push(FileChange {
                path: path.clone(),
                kind: ChangeKind::Created,
                before: None,
                after: current.files.get(&path).cloned(),
                patch,
            });
        }
        for path in delta.modified {
            let patch = build_patch(
                &path,
                Some(&relative_path(baseline_root, &path)),
                Some(&relative_path(workspace_root, &path)),
            )?;
            changes.push(FileChange {
                path: path.clone(),
                kind: ChangeKind::Modified,
                before: baseline.files.get(&path).cloned(),
                after: current.files.get(&path).cloned(),
                patch,
            });
        }
        for path in delta.deleted {
            let patch = build_patch(&path, Some(&relative_path(baseline_root, &path)), None)?;
            changes.push(FileChange {
                path: path.clone(),
                kind: ChangeKind::Deleted,
                before: baseline.files.get(&path).cloned(),
                after: None,
                patch,
            });
        }
        Ok(Self::from_changes(changes))
    }

    pub(crate) fn from_changes(changes: Vec<FileChange>) -> Self {
        let patch = changes.iter().map(|change| change.patch.as_str()).collect::<String>();
        let digest = format!(
            "sha256:{:x}",
            Sha256::digest(format!("{}:{patch}", serde_json::to_string(&changes).unwrap_or_default()).as_bytes())
        );
        Self { changes, patch, digest }
    }
}

fn build_patch(relative: &str, before: Option<&Path>, after: Option<&Path>) -> Result<String, SandboxError> {
    let old = read_optional_text(before)?;
    let new = read_optional_text(after)?;
    let mut output = TextDiff::from_lines(&old, &new)
        .unified_diff()
        .header(&format!("a/{relative}"), &format!("b/{relative}"))
        .to_string();
    if !output.ends_with('\n') {
        output.push('\n');
    }
    Ok(output)
}

fn read_optional_text(path: Option<&Path>) -> Result<String, SandboxError> {
    let Some(path) = path else {
        return Ok(String::new());
    };
    let bytes = fs::read(path).map_err(|error| SandboxError::io(path, error))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
