use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use super::error::{ContextMemoryError, ContextMemoryResult};
use super::model::{ContextHash, ContextSource};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(super) struct ContextBlobStore {
    directory: Option<PathBuf>,
    inline: BTreeMap<ContextHash, String>,
}

impl ContextBlobStore {
    pub(super) fn in_memory() -> Self {
        Self {
            directory: None,
            inline: BTreeMap::new(),
        }
    }

    pub(super) fn open(directory: PathBuf) -> Self {
        Self {
            directory: Some(directory),
            inline: BTreeMap::new(),
        }
    }

    pub(super) fn put(&mut self, source: &ContextSource) -> ContextMemoryResult<ContextHash> {
        let hash = ContextHash::digest(&source.content);
        if self.directory.is_none() {
            self.inline
                .entry(hash.clone())
                .or_insert_with(|| source.content.clone());
            return Ok(hash);
        }

        let path = self.blob_path(&hash);
        if !path.is_file() {
            let directory = self
                .directory
                .as_ref()
                .expect("persistent blob store always has a directory");
            fs::create_dir_all(directory).map_err(|source| ContextMemoryError::Io {
                path: directory.clone(),
                source,
            })?;
            let temporary = directory.join(format!(
                ".{}.{}.{}.tmp",
                hash.as_str(),
                std::process::id(),
                TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ));
            if let Err(source) = fs::write(&temporary, source.content.as_bytes()) {
                let _ = fs::remove_file(&temporary);
                return Err(ContextMemoryError::Io {
                    path: temporary,
                    source,
                });
            }
            if let Err(source) = fs::rename(&temporary, &path) {
                let _ = fs::remove_file(&temporary);
                if !path.is_file() {
                    return Err(ContextMemoryError::Io {
                        path: path.clone(),
                        source,
                    });
                }
            }
        }
        Ok(hash)
    }

    pub(super) fn get(&self, hash: &ContextHash) -> ContextMemoryResult<String> {
        if let Some(content) = self.inline.get(hash) {
            return Ok(content.clone());
        }
        let Some(directory) = &self.directory else {
            return Err(ContextMemoryError::MissingBlob(hash.as_str().to_string()));
        };
        let path = directory.join(hash.as_str());
        fs::read_to_string(&path).map_err(|source| {
            if source.kind() == std::io::ErrorKind::NotFound {
                ContextMemoryError::MissingBlob(hash.as_str().to_string())
            } else {
                ContextMemoryError::Io { path, source }
            }
        })
    }

    fn blob_path(&self, hash: &ContextHash) -> PathBuf {
        self.directory
            .as_ref()
            .expect("persistent blob store always has a directory")
            .join(hash.as_str())
    }
}
