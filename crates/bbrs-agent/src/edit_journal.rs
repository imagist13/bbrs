use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

/// In-memory undo journal for workspace edits made during one agent run.
///
/// The journal records the first pre-edit bytes for every file touched by the
/// structured Edit/Write tools. A failed, aborted, or incomplete run restores
/// those files before returning control to the host.
pub(crate) struct EditJournal {
    workspace: PathBuf,
    originals: BTreeMap<PathBuf, Option<Vec<u8>>>,
    finished: bool,
}

impl EditJournal {
    pub(crate) fn new(workspace: &Path) -> io::Result<Self> {
        let workspace = workspace
            .canonicalize()
            .unwrap_or_else(|_| std::path::absolute(workspace).unwrap_or_else(|_| workspace.to_path_buf()));
        Ok(Self {
            workspace,
            originals: BTreeMap::new(),
            finished: false,
        })
    }

    pub(crate) fn capture(&mut self, path: &Path) -> io::Result<()> {
        let path = std::path::absolute(if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.workspace.join(path)
        })?;
        let path = if path.exists() {
            path.canonicalize()?
        } else {
            match (
                path.parent().and_then(|parent| parent.canonicalize().ok()),
                path.file_name(),
            ) {
                (Some(parent), Some(name)) => parent.join(name),
                _ => path,
            }
        };
        if !path.starts_with(&self.workspace) {
            return Err(io::Error::new(
                ErrorKind::PermissionDenied,
                format!(
                    "edit target {} is outside workspace {}",
                    path.display(),
                    self.workspace.display()
                ),
            ));
        }
        if self.originals.contains_key(&path) {
            return Ok(());
        }
        let original = match fs::read(&path) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        self.originals.insert(path, original);
        Ok(())
    }

    pub(crate) fn validate_utf8(&self) -> Result<(), String> {
        let mut corrupt = Vec::new();
        for (path, original) in &self.originals {
            let current = match fs::read(path) {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(format!("failed to validate {}: {error}", path.display())),
            };
            if std::str::from_utf8(&current).is_err() {
                corrupt.push(path.display().to_string());
                continue;
            }
            let before_replacements = original
                .as_deref()
                .map(|bytes| String::from_utf8_lossy(bytes).matches('\u{FFFD}').count())
                .unwrap_or(0);
            let after_replacements = String::from_utf8_lossy(&current).matches('\u{FFFD}').count();
            if after_replacements > before_replacements {
                corrupt.push(path.display().to_string());
            }
        }
        if corrupt.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "edited files contain invalid or damaged UTF-8: {}",
                corrupt.join(", ")
            ))
        }
    }

    pub(crate) fn commit(mut self) {
        self.finished = true;
    }

    pub(crate) fn rollback(&mut self) -> io::Result<Vec<PathBuf>> {
        let mut restored = Vec::new();
        for (path, original) in &self.originals {
            match original {
                Some(bytes) => fs::write(path, bytes)?,
                None => match fs::remove_file(path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                },
            }
            restored.push(path.clone());
        }
        self.finished = true;
        Ok(restored)
    }
}

impl Drop for EditJournal {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.rollback();
        }
    }
}
