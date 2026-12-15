use std::path::Path;

use super::super::error::{FrameError, Result};
use super::super::model::MemoryFrame;
use super::checksum::verify_frames;

pub(super) fn parse_records(path: &Path, content: &str) -> Result<(Vec<MemoryFrame>, usize, bool)> {
    let mut records = Vec::new();
    let mut offset = 0usize;
    let mut valid_bytes = 0usize;
    let mut nonempty = Vec::new();
    for line in content.split_inclusive('\n') {
        let line_start = offset;
        offset += line.len();
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            nonempty.push((line_start, offset, trimmed));
        }
        valid_bytes = offset;
    }
    if offset < content.len() {
        let trimmed = content[offset..].trim();
        if !trimmed.is_empty() {
            nonempty.push((offset, content.len(), trimmed));
        }
        valid_bytes = content.len();
    }
    let mut torn_tail = false;
    for (index, (_, _, line)) in nonempty.iter().enumerate() {
        match serde_json::from_str::<MemoryFrame>(line) {
            Ok(frame) => records.push(frame),
            Err(source) if index + 1 == nonempty.len() => {
                let (start, _, _) = nonempty[index];
                valid_bytes = start;
                torn_tail = true;
                tracing::debug!(target: "bbrs_memory", path = %path.display(), error = %source, "ignoring incomplete trailing memory frame");
                break;
            }
            Err(source) => {
                return Err(FrameError::Json {
                    line: index + 1,
                    source,
                });
            }
        }
    }
    verify_frames(&records).map_err(|error| match error {
        FrameError::InvalidFrame { line, reason } => FrameError::InvalidFrame {
            line,
            reason: format!("frame store {}: {reason}", path.display()),
        },
        other => other,
    })?;
    Ok((records, valid_bytes, torn_tail))
}
