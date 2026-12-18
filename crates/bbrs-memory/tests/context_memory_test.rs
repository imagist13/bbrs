use std::fs;

use tempfile::tempdir;

use bbrs_memory::context_memory::{
    ContextChange, ContextMemory, ContextMemoryState, ContextScope, ContextSource, MAX_CONTEXT_SOURCE_BYTES,
};

fn source(key: &str, content: &str) -> ContextSource {
    ContextSource::new(key, ContextScope::Project, content).expect("valid context source")
}

#[test]
fn initial_context_is_stable_and_reused_content_is_content_addressed() {
    let dir = tempdir().expect("temp directory");
    let blobs = dir.path().join("blobs");
    let mut memory = ContextMemory::open(blobs.clone(), ContextMemoryState::default());

    let changes = memory
        .sync(
            vec![
                source("memory/a.md", "shared content"),
                source("memory/b.md", "shared content"),
            ],
            0,
        )
        .expect("initialize context");
    assert!(changes.is_empty());
    assert_eq!(memory.state().epoch(), 1);
    assert_eq!(fs::read_dir(&blobs).expect("blob directory").count(), 1);

    let baseline = memory.render_initial().expect("render baseline");
    assert!(baseline.contains("key=\"memory/a.md\""));
    assert!(baseline.contains("key=\"memory/b.md\""));
    assert_eq!(baseline.matches("shared content").count(), 2);

    let changes = memory
        .sync(
            vec![
                source("memory/a.md", "shared content"),
                source("memory/b.md", "shared content"),
            ],
            1,
        )
        .expect("sync unchanged context");
    assert!(changes.is_empty());
    assert!(
        memory
            .render_changes(&changes)
            .expect("render empty changes")
            .is_empty()
    );
}

#[test]
fn sync_emits_only_changes_and_removals() {
    let mut memory = ContextMemory::in_memory();
    memory
        .sync(
            vec![
                source("memory/keep.md", "keep"),
                source("memory/change.md", "old value"),
            ],
            0,
        )
        .expect("initialize context");

    let changes = memory
        .sync(
            vec![
                source("memory/keep.md", "keep"),
                source("memory/change.md", "new value"),
            ],
            2,
        )
        .expect("update context");
    assert_eq!(changes.len(), 1);
    assert!(matches!(
        &changes[0],
        ContextChange::Upsert { key, .. } if key.as_str() == "memory/change.md"
    ));
    let update = memory.render_changes(&changes).expect("render update");
    assert!(update.contains("new value"));
    assert!(!update.contains("old value"));

    let changes = memory
        .sync(vec![source("memory/change.md", "new value")], 3)
        .expect("remove context");
    assert_eq!(changes.len(), 1);
    assert!(matches!(
        &changes[0],
        ContextChange::Remove { key } if key.as_str() == "memory/keep.md"
    ));
    assert!(
        memory
            .render_changes(&changes)
            .expect("render removal")
            .contains("no longer applies")
    );
}

#[test]
fn persisted_state_reopens_and_epoch_replaces_the_baseline() {
    let dir = tempdir().expect("temp directory");
    let blobs = dir.path().join("blobs");
    let mut memory = ContextMemory::open(blobs.clone(), ContextMemoryState::default());
    memory.sync(vec![source("memory/a.md", "v1")], 0).expect("initialize");
    memory.sync(vec![source("memory/a.md", "v2")], 1).expect("update");
    let state = memory.state().clone();

    let mut reopened = ContextMemory::open(blobs, state);
    assert!(reopened.render_initial().expect("render v1 baseline").contains("v1"));

    reopened.begin_epoch(2);
    let baseline = reopened.render_initial().expect("render new baseline");
    assert!(baseline.contains("v2"));
    assert!(!baseline.contains(">v1<"));
    assert_eq!(reopened.state().epoch(), 2);
    assert_eq!(reopened.state().initial(), reopened.state().current());
}

#[test]
fn oversized_source_is_rejected_without_mutating_the_state() {
    let mut memory = ContextMemory::in_memory();
    memory
        .sync(vec![source("memory/a.md", "small")], 0)
        .expect("initialize");
    let before = memory.state().clone();

    let oversized = "x".repeat(MAX_CONTEXT_SOURCE_BYTES + 1);
    assert!(ContextSource::new("memory/large.md", ContextScope::Project, oversized).is_err());
    assert_eq!(memory.state(), &before);
}

#[test]
fn workspace_instructions_render_before_memory_with_a_mandatory_preamble() {
    let mut memory = ContextMemory::in_memory();
    memory
        .sync(
            vec![
                source("memory/preferences.md", "prefers short responses"),
                ContextSource::new(
                    "instruction/project/AGENTS.md",
                    ContextScope::Project,
                    "Release notes must start with [stable].",
                )
                .expect("instruction source"),
            ],
            0,
        )
        .expect("initialize");

    let baseline = memory.render_initial().expect("render baseline");
    let instruction = baseline.find("workspace instructions").expect("instruction wrapper");
    let context = baseline.find("current context").expect("memory wrapper");
    assert!(instruction < context);
    assert!(baseline.contains("mandatory task context"));
    assert!(baseline.contains("Release notes must start with [stable]."));
}
