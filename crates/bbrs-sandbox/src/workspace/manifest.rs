use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::error::SandboxError;
use super::sandbox::SandboxOptions;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileFingerprint {
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceManifest {
    pub files: BTreeMap<String, FileFingerprint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ManifestDelta {
    pub created: Vec<String>,
    pub modified: Vec<String>,
    pub deleted: Vec<String>,
}

impl WorkspaceManifest {
    pub fn capture(root: &Path, options: &SandboxOptions) -> Result<Self, SandboxError> {
        let mut files = BTreeMap::new();
        visit(root, root, options, &mut files)?;
        Ok(Self { files })
    }

    pub(crate) fn diff(&self, current: &Self) -> ManifestDelta {
        let mut delta = ManifestDelta {
            created: Vec::new(),
            modified: Vec::new(),
            deleted: Vec::new(),
        };
        for (path, fingerprint) in &current.files {
            match self.files.get(path) {
                None => delta.created.push(path.clone()),
                Some(previous) if previous != fingerprint => delta.modified.push(path.clone()),
                Some(_) => {}
            }
        }
        for path in self.files.keys() {
            if !current.files.contains_key(path) {
                delta.deleted.push(path.clone());
            }
        }
        delta
    }

    pub fn digest(&self) -> String {
        let bytes = serde_json::to_vec(self).expect("workspace manifest serialization cannot fail");
        format!("sha256:{:x}", Sha256::digest(bytes))
    }

    pub fn changed_paths(&self, other: &Self) -> Vec<String> {
        let delta = self.diff(other);
        let mut paths = Vec::with_capacity(delta.created.len() + delta.modified.len() + delta.deleted.len());
        paths.extend(delta.created);
        paths.extend(delta.modified);
        paths.extend(delta.deleted);
        paths.sort();
        paths
    }
}

pub(crate) fn copy_workspace(source: &Path, destination: &Path, options: &SandboxOptions) -> Result<(), SandboxError> {
    copy_directory(source, source, destination, options)
}

fn copy_directory(
    root: &Path,
    current: &Path,
    destination: &Path,
    options: &SandboxOptions,
) -> Result<(), SandboxError> {
    fs::create_dir_all(destination).map_err(|error| SandboxError::io(destination, error))?;
    for entry in fs::read_dir(current).map_err(|error| SandboxError::io(current, error))? {
        let entry = entry.map_err(|error| SandboxError::io(current, error))?;
        let path = entry.path();
        let file_type = entry.file_type().map_err(|error| SandboxError::io(&path, error))?;
        if file_type.is_symlink() {
            return Err(SandboxError::UnsupportedSymlink(path));
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|_| SandboxError::InvalidMetadata(format!("path escaped source: {}", path.display())))?;
        if options.is_ignored(relative) {
            continue;
        }
        let target = destination.join(entry.file_name());
        if file_type.is_dir() {
            copy_directory(root, &path, &target, options)?;
        } else if file_type.is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|error| SandboxError::io(parent, error))?;
            }
            fs::copy(&path, &target).map_err(|error| SandboxError::io(&target, error))?;
        } else {
            return Err(SandboxError::UnsupportedEntry(path));
        }
    }
    Ok(())
}

fn visit(
    root: &Path,
    current: &Path,
    options: &SandboxOptions,
    files: &mut BTreeMap<String, FileFingerprint>,
) -> Result<(), SandboxError> {
    for entry in fs::read_dir(current).map_err(|error| SandboxError::io(current, error))? {
        let entry = entry.map_err(|error| SandboxError::io(current, error))?;
        let path = entry.path();
        let file_type = entry.file_type().map_err(|error| SandboxError::io(&path, error))?;
        if file_type.is_symlink() {
            return Err(SandboxError::UnsupportedSymlink(path));
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|_| SandboxError::InvalidMetadata(format!("path escaped root: {}", path.display())))?;
        if options.is_ignored(relative) {
            continue;
        }
        if file_type.is_dir() {
            visit(root, &path, options, files)?;
        } else if file_type.is_file() {
            let key = normalize_relative(relative);
            files.insert(key, fingerprint(&path)?);
        } else {
            return Err(SandboxError::UnsupportedEntry(path));
        }
    }
    Ok(())
}

fn fingerprint(path: &Path) -> Result<FileFingerprint, SandboxError> {
    let metadata = fs::metadata(path).map_err(|error| SandboxError::io(path, error))?;
    let mut file = fs::File::open(path).map_err(|error| SandboxError::io(path, error))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|error| SandboxError::io(path, error))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(FileFingerprint {
        size: metadata.len(),
        sha256: format!("sha256:{:x}", hasher.finalize()),
    })
}

pub(crate) fn normalize_relative(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            std::path::Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

pub(crate) fn relative_path(root: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(root.to_path_buf(), |path, part| path.join(part))
}
