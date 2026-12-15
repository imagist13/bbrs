use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};

use super::super::model::{FramePayload, MemoryFrame};

pub fn active_frame_ids(frames: &[MemoryFrame], as_of: DateTime<Utc>) -> HashSet<String> {
    let mut invalidated: HashSet<&str> = HashSet::new();
    for frame in frames {
        invalidated.extend(frame.supersedes.iter().map(String::as_str));
        invalidated.extend(frame.retracts.iter().map(String::as_str));
    }
    let mut latest_by_key: HashMap<&str, &MemoryFrame> = HashMap::new();
    for frame in frames {
        if let Some(key) = frame.logical_key.as_deref() {
            latest_by_key
                .entry(key)
                .and_modify(|current| {
                    if frame.valid_from >= current.valid_from {
                        *current = frame;
                    }
                })
                .or_insert(frame);
        }
    }
    frames
        .iter()
        .filter(|frame| {
            frame.valid_from <= as_of
                && frame.valid_until.is_none_or(|until| until > as_of)
                && !invalidated.contains(frame.id.as_str())
                && frame
                    .logical_key
                    .as_deref()
                    .is_none_or(|key| latest_by_key.get(key).is_some_and(|latest| latest.id == frame.id))
        })
        .map(|frame| frame.id.clone())
        .collect()
}

pub(super) fn active_frames(frames: &[MemoryFrame], as_of: DateTime<Utc>) -> Vec<MemoryFrame> {
    let active = active_frame_ids(frames, as_of);
    frames
        .iter()
        .filter(|frame| active.contains(&frame.id))
        .cloned()
        .collect()
}

pub(super) fn current_artifact_ids(frames: &[MemoryFrame]) -> HashSet<String> {
    let mut latest_by_path: HashMap<String, &MemoryFrame> = HashMap::new();
    for frame in frames {
        let FramePayload::Artifact { paths, .. } = &frame.payload else {
            continue;
        };
        for path in paths {
            latest_by_path
                .entry(path.clone())
                .and_modify(|current| {
                    if frame.seq > current.seq {
                        *current = frame;
                    }
                })
                .or_insert(frame);
        }
    }
    latest_by_path.values().map(|frame| frame.id.clone()).collect()
}
