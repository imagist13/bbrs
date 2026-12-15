use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde_json::to_vec;
use uuid::Uuid;

use super::super::error::{FrameError, Result};
use super::super::model::{FrameDraft, MemoryFrame};
use super::checksum::checksum;
use super::recovery::parse_records;

pub struct FrameStore {
    path: Option<PathBuf>,
    frames: Vec<MemoryFrame>,
}

impl FrameStore {
    pub fn in_memory() -> Self {
        Self {
            path: None,
            frames: Vec::new(),
        }
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| FrameError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let content = match fs::read_to_string(&path) {
            Ok(content) => content,
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&path)
                    .map_err(|source| FrameError::Io {
                        path: path.clone(),
                        source,
                    })?;
                return Ok(Self {
                    path: Some(path),
                    frames: Vec::new(),
                });
            }
            Err(source) => {
                return Err(FrameError::Io {
                    path: path.clone(),
                    source,
                });
            }
        };
        let (frames, valid_bytes, torn_tail) = parse_records(&path, &content)?;
        if torn_tail {
            let file = OpenOptions::new()
                .write(true)
                .open(&path)
                .map_err(|source| FrameError::Io {
                    path: path.clone(),
                    source,
                })?;
            file.set_len(valid_bytes as u64).map_err(|source| FrameError::Io {
                path: path.clone(),
                source,
            })?;
            file.sync_data().map_err(|source| FrameError::Io {
                path: path.clone(),
                source,
            })?;
        }
        Ok(Self {
            path: Some(path),
            frames,
        })
    }

    pub fn frames(&self) -> &[MemoryFrame] {
        &self.frames
    }

    pub fn append(&mut self, draft: FrameDraft) -> Result<MemoryFrame> {
        validate_draft(&draft)?;
        let now = Utc::now();
        let previous_checksum = self.frames.last().map(|frame| frame.checksum.clone());
        let seq = self.frames.last().map_or(1, |frame| frame.seq.saturating_add(1));
        let mut frame = MemoryFrame {
            id: Uuid::now_v7().to_string(),
            seq,
            parent_ids: draft.parent_ids,
            session_id: draft.session_id,
            turn_id: draft.turn_id,
            scope: draft.scope,
            kind: draft.kind,
            logical_key: draft.logical_key,
            payload: draft.payload,
            sources: draft.sources,
            supersedes: draft.supersedes,
            retracts: draft.retracts,
            created_at: now,
            valid_from: draft.valid_from.unwrap_or(now),
            valid_until: draft.valid_until,
            confidence: draft.confidence,
            previous_checksum,
            checksum: String::new(),
        };
        frame.checksum = checksum(&frame)?;
        let mut encoded = to_vec(&frame).map_err(|source| FrameError::Json {
            line: seq as usize,
            source,
        })?;
        encoded.push(b'\n');
        if let Some(path) = &self.path {
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .map_err(|source| FrameError::Io {
                    path: path.clone(),
                    source,
                })?;
            file.write_all(&encoded).map_err(|source| FrameError::Io {
                path: path.clone(),
                source,
            })?;
            file.sync_data().map_err(|source| FrameError::Io {
                path: path.clone(),
                source,
            })?;
        }
        self.frames.push(frame.clone());
        Ok(frame)
    }

    pub fn verify(&self) -> Result<()> {
        super::checksum::verify_frames(&self.frames)
    }
}

fn validate_draft(draft: &FrameDraft) -> Result<()> {
    if draft.kind != draft.payload.kind() {
        return Err(FrameError::InvalidDraft(format!(
            "frame kind {:?} does not match payload kind {:?}",
            draft.kind,
            draft.payload.kind()
        )));
    }
    if draft.logical_key.as_deref().is_some_and(|key| key.trim().is_empty()) {
        return Err(FrameError::InvalidDraft(
            "logical key must not be empty when provided".to_string(),
        ));
    }
    if draft
        .valid_until
        .is_some_and(|until| until < draft.valid_from.unwrap_or_else(Utc::now))
    {
        return Err(FrameError::InvalidDraft("valid_until precedes valid_from".to_string()));
    }
    Ok(())
}
