use std::fs::{self, OpenOptions};
use std::io::Write;

use chrono::{Duration, Utc};
use tempfile::tempdir;

use bbrs_memory::frame::{
    EvidenceOutcome, FrameDraft, FrameError, FrameKind, FramePayload, FrameStore, MemoryScope, WorkingView,
    active_frame_ids,
};

#[test]
fn persisted_frames_reopen_with_a_verified_checksum_chain() {
    let dir = tempdir().expect("temp directory");
    let path = dir.path().join("frames.jsonl");
    let mut store = FrameStore::open(&path).expect("open frame store");

    let goal = store
        .append(FrameDraft::new(
            FrameKind::Goal,
            FramePayload::Goal {
                text: "Ship the memory update".to_string(),
            },
        ))
        .expect("append goal");
    let fact = store
        .append(
            FrameDraft::new(
                FrameKind::Fact,
                FramePayload::Fact {
                    text: "The project uses Rust".to_string(),
                },
            )
            .with_parent(goal.id.clone()),
        )
        .expect("append fact");

    assert_eq!(fact.seq, 2);
    assert_eq!(fact.previous_checksum.as_deref(), Some(goal.checksum.as_str()));

    let reopened = FrameStore::open(&path).expect("reopen frame store");
    assert_eq!(reopened.frames().len(), 2);
    reopened.verify().expect("verify reopened frame chain");
    assert_eq!(reopened.frames()[1].parent_ids, vec![goal.id]);
}

#[test]
fn reopening_rejects_a_tampered_middle_record() {
    let dir = tempdir().expect("temp directory");
    let path = dir.path().join("frames.jsonl");
    let mut store = FrameStore::open(&path).expect("open frame store");
    store
        .append(FrameDraft::new(
            FrameKind::Fact,
            FramePayload::Fact {
                text: "original value".to_string(),
            },
        ))
        .expect("append first fact");
    store
        .append(FrameDraft::new(
            FrameKind::Fact,
            FramePayload::Fact {
                text: "second fact".to_string(),
            },
        ))
        .expect("append second fact");

    let content = fs::read_to_string(&path).expect("read frame file");
    let tampered = content.replacen("original value", "changed value", 1);
    assert_ne!(content, tampered);
    fs::write(&path, tampered).expect("write tampered frame file");

    let error = match FrameStore::open(&path) {
        Ok(_) => panic!("tampered store must be rejected"),
        Err(error) => error,
    };
    assert!(matches!(error, FrameError::InvalidFrame { .. }));
}

#[test]
fn reopening_discards_only_an_incomplete_tail_record() {
    let dir = tempdir().expect("temp directory");
    let path = dir.path().join("frames.jsonl");
    let mut store = FrameStore::open(&path).expect("open frame store");
    store
        .append(FrameDraft::new(
            FrameKind::Fact,
            FramePayload::Fact {
                text: "durable fact".to_string(),
            },
        ))
        .expect("append durable fact");

    let mut file = OpenOptions::new()
        .append(true)
        .open(&path)
        .expect("open frame file for torn tail");
    file.write_all(br#"{"id":"incomplete""#).expect("write incomplete tail");

    let reopened = FrameStore::open(&path).expect("recover frame store");
    assert_eq!(reopened.frames().len(), 1);
    reopened.verify().expect("recovered chain remains valid");
    assert!(
        !fs::read_to_string(&path)
            .expect("reread recovered file")
            .contains("incomplete")
    );
}

#[test]
fn logical_keys_override_older_facts_and_retraction_removes_the_latest() {
    let mut store = FrameStore::in_memory();
    let first = store
        .append(
            FrameDraft::new(
                FrameKind::Fact,
                FramePayload::Fact {
                    text: "build is red".to_string(),
                },
            )
            .with_scope(MemoryScope::Session)
            .with_logical_key("project:build-status"),
        )
        .expect("append first status");
    let second = store
        .append(
            FrameDraft::new(
                FrameKind::Fact,
                FramePayload::Fact {
                    text: "build is green".to_string(),
                },
            )
            .with_scope(MemoryScope::Session)
            .with_logical_key("project:build-status"),
        )
        .expect("append replacement status");

    let active = active_frame_ids(store.frames(), Utc::now());
    assert!(!active.contains(&first.id));
    assert!(active.contains(&second.id));

    store
        .append(
            FrameDraft::new(
                FrameKind::Fact,
                FramePayload::Fact {
                    text: "status is stale".to_string(),
                },
            )
            .retracting([second.id.clone()]),
        )
        .expect("retract replacement status");

    let active = active_frame_ids(store.frames(), Utc::now());
    assert!(!active.contains(&first.id));
    assert!(!active.contains(&second.id));
}

#[test]
fn evidence_stops_applying_after_a_newer_artifact_revision() {
    let now = Utc::now();
    let mut store = FrameStore::in_memory();
    let old_artifact = store
        .append(
            FrameDraft::new(
                FrameKind::Artifact,
                FramePayload::Artifact {
                    paths: vec!["src/lib.rs".to_string()],
                    revision: "one".to_string(),
                    operation: "Edit".to_string(),
                },
            )
            .in_session("session", Some("turn".to_string()))
            .with_validity(now - Duration::seconds(2), None),
        )
        .expect("append old artifact");
    let evidence = store
        .append(
            FrameDraft::new(
                FrameKind::Evidence,
                FramePayload::Evidence {
                    requirement: "tests".to_string(),
                    artifact_ids: vec![old_artifact.id.clone()],
                    outcome: EvidenceOutcome::Passed,
                    summary: "tests passed".to_string(),
                    coverage: Some("tests".to_string()),
                },
            )
            .in_session("session", Some("turn".to_string()))
            .with_validity(now - Duration::seconds(1), None),
        )
        .expect("append evidence");
    let new_artifact = store
        .append(
            FrameDraft::new(
                FrameKind::Artifact,
                FramePayload::Artifact {
                    paths: vec!["src/lib.rs".to_string()],
                    revision: "two".to_string(),
                    operation: "Edit".to_string(),
                },
            )
            .in_session("session", Some("turn".to_string()))
            .with_validity(now, None),
        )
        .expect("append new artifact");

    let view = WorkingView::project(store.frames(), "session", "turn", now);
    assert_eq!(view.artifacts.len(), 1);
    assert_eq!(view.artifacts[0].id, new_artifact.id);
    assert_eq!(view.evidence.len(), 1);
    assert_eq!(view.evidence[0].frame.id, evidence.id);
    assert!(!view.evidence[0].applies_to_current_artifact);
}
