use std::fs;

use bbrs_sandbox::{ChangeKind, SandboxOptions, SandboxState, VerificationState, WorkspaceError, WorkspaceSandbox};
use tempfile::tempdir;

fn fixture() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let temp = tempdir().unwrap();
    let source = temp.path().join("source");
    let root = temp.path().join("transaction");
    fs::create_dir_all(source.join("src")).unwrap();
    fs::write(source.join("src/lib.rs"), "old\n").unwrap();
    fs::write(source.join("untracked.txt"), "user work\n").unwrap();
    fs::create_dir_all(source.join("target")).unwrap();
    fs::write(source.join("target/ignored"), "ignored\n").unwrap();
    (temp, source, root)
}

#[test]
fn transaction_snapshots_dirty_workspace_and_discards_safely() {
    let (_temp, source, root) = fixture();
    let sandbox = WorkspaceSandbox::create(&source, &root, SandboxOptions::default()).unwrap();
    assert_eq!(
        fs::read_to_string(sandbox.workspace_root().join("untracked.txt")).unwrap(),
        "user work\n"
    );
    assert!(!sandbox.workspace_root().join("target/ignored").exists());
    assert!(sandbox.home_root().is_dir());
    assert!(sandbox.temp_root().is_dir());
    sandbox.discard().unwrap();
    assert!(!root.exists());
    assert!(source.join("src/lib.rs").exists());
}

#[test]
fn verified_selected_apply_updates_only_requested_paths() {
    let (_temp, source, root) = fixture();
    let mut sandbox = WorkspaceSandbox::create(&source, &root, SandboxOptions::default()).unwrap();
    fs::write(sandbox.workspace_root().join("src/lib.rs"), "new\n").unwrap();
    fs::write(sandbox.workspace_root().join("created.txt"), "created\n").unwrap();

    assert_eq!(sandbox.verification_state().unwrap(), VerificationState::Missing);
    assert!(matches!(
        sandbox.create_verified_apply_plan().unwrap_err(),
        WorkspaceError::VerificationRequired(_)
    ));
    sandbox
        .record_verification(vec!["cargo".into(), "test".into()], Some(0))
        .unwrap();
    let plan = sandbox
        .create_verified_apply_plan_for(&["src/lib.rs".to_string()])
        .unwrap();
    let report = sandbox.apply(&plan).unwrap();
    assert_eq!(report.applied_paths, vec!["src/lib.rs"]);
    assert_eq!(fs::read_to_string(source.join("src/lib.rs")).unwrap(), "new\n");
    assert!(!source.join("created.txt").exists());
    assert_eq!(sandbox.state(), SandboxState::Applied);
}

#[test]
fn editing_after_verification_makes_plan_stale() {
    let (_temp, source, root) = fixture();
    let mut sandbox = WorkspaceSandbox::create(&source, &root, SandboxOptions::default()).unwrap();
    fs::write(sandbox.workspace_root().join("src/lib.rs"), "first\n").unwrap();
    sandbox
        .record_verification(vec!["cargo".into(), "test".into()], Some(0))
        .unwrap();
    let plan = sandbox.create_verified_apply_plan().unwrap();
    fs::write(sandbox.workspace_root().join("src/lib.rs"), "second\n").unwrap();
    assert_eq!(sandbox.verification_state().unwrap(), VerificationState::Stale);
    assert!(matches!(sandbox.apply(&plan), Err(WorkspaceError::StaleApplyPlan)));

    let diff = sandbox.diff().unwrap();
    assert_eq!(diff.changes.len(), 1);
    assert_eq!(diff.changes[0].kind, ChangeKind::Modified);
}

#[test]
fn concurrent_source_change_is_rejected_without_overwrite() {
    let (_temp, source, root) = fixture();
    let sandbox = WorkspaceSandbox::create(&source, &root, SandboxOptions::default()).unwrap();
    fs::write(sandbox.workspace_root().join("created.txt"), "candidate\n").unwrap();
    fs::write(source.join("src/lib.rs"), "user changed\n").unwrap();
    assert!(matches!(
        sandbox.create_apply_plan(),
        Err(WorkspaceError::SourceConflict { .. })
    ));
    assert_eq!(fs::read_to_string(source.join("src/lib.rs")).unwrap(), "user changed\n");
}
