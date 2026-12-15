use bbrs_memory::frame::{FrameDraft, FrameKind, FramePayload, MemoryFrame, MemoryScope, SourceRef};

pub(super) fn summary_frame(frames: &[MemoryFrame], session_id: &str, turn_id: &str, summary_text: &str) -> FrameDraft {
    let session_frames: Vec<&MemoryFrame> = frames
        .iter()
        .filter(|frame| frame.session_id.as_deref() == Some(session_id))
        .collect();
    let previous = session_frames
        .iter()
        .rev()
        .copied()
        .find(|frame| matches!(frame.payload, FramePayload::Summary { .. }));
    let previous_seq = previous.map_or(0, |frame| frame.seq);
    let new_parents: Vec<&MemoryFrame> = session_frames
        .iter()
        .copied()
        .filter(|frame| frame.seq > previous_seq)
        .collect();
    let mut parent_ids: Vec<String> = new_parents.iter().map(|frame| frame.id.clone()).collect();
    if let Some(previous) = previous {
        parent_ids.push(previous.id.clone());
    }
    let start = new_parents
        .iter()
        .map(|frame| frame.seq)
        .min()
        .unwrap_or(previous_seq.max(1));
    let end = new_parents.iter().map(|frame| frame.seq).max().unwrap_or(previous_seq);
    FrameDraft::new(
        FrameKind::Summary,
        FramePayload::Summary {
            text: summary_text.to_string(),
            covered_seq_start: start,
            covered_seq_end: end,
        },
    )
    .with_scope(MemoryScope::Session)
    .in_session(session_id, Some(turn_id.to_string()))
    .with_source(SourceRef::External {
        kind: "context_compaction".to_string(),
        reference: turn_id.to_string(),
    })
    .with_parents(parent_ids)
}
