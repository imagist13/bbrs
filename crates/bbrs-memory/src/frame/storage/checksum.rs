use serde_json::to_vec;
use sha2::{Digest, Sha256};

use super::super::error::{FrameError, Result};
use super::super::model::MemoryFrame;

pub(super) fn checksum(frame: &MemoryFrame) -> Result<String> {
    let mut unsigned = frame.clone();
    unsigned.checksum.clear();
    let bytes = to_vec(&unsigned).map_err(|source| FrameError::Json { line: 0, source })?;
    let digest = Sha256::digest(bytes);
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub(super) fn verify_frames(frames: &[MemoryFrame]) -> Result<()> {
    let mut previous: Option<&str> = None;
    for (index, frame) in frames.iter().enumerate() {
        let expected_seq = index as u64 + 1;
        if frame.seq != expected_seq {
            return Err(FrameError::InvalidFrame {
                line: index + 1,
                reason: format!("expected sequence {expected_seq}, found {}", frame.seq),
            });
        }
        if frame.previous_checksum.as_deref() != previous {
            return Err(FrameError::InvalidFrame {
                line: index + 1,
                reason: "previous checksum does not match the preceding frame".to_string(),
            });
        }
        let calculated = checksum(frame).map_err(|source| FrameError::InvalidFrame {
            line: index + 1,
            reason: source.to_string(),
        })?;
        if calculated != frame.checksum {
            return Err(FrameError::InvalidFrame {
                line: index + 1,
                reason: "checksum mismatch".to_string(),
            });
        }
        previous = Some(&frame.checksum);
    }
    Ok(())
}
