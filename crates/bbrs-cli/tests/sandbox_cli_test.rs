use std::fs;
use std::process::Command;

use bbrs_sandbox::{SandboxOptions, WorkspaceSandbox};
use tempfile::tempdir;

fn bbrs() -> Command {
    Command::new(env!("CARGO_BIN_EXE_bbrs"))
}

#[test]
fn sandbox_commands_review_apply_selected_and_discard() {
    let temp = tempdir().unwrap();
    let source = temp.path().join("source");
    let root = temp.path().join("sandbox");
    fs::create_dir_all(source.join("src")).unwrap();
    fs::write(source.join("src/lib.txt"), "old\n").unwrap();

    let sandbox = WorkspaceSandbox::create(&source, &root, SandboxOptions::default()).unwrap();
    fs::write(sandbox.workspace_root().join("src/lib.txt"), "new\n").unwrap();
    fs::write(sandbox.workspace_root().join("created.txt"), "created\n").unwrap();

    let status = bbrs().args(["sandbox", "status"]).arg(&root).output().unwrap();
    assert!(status.status.success(), "{}", String::from_utf8_lossy(&status.stderr));
    let status_stdout = String::from_utf8_lossy(&status.stdout);
    assert!(status_stdout.contains("changed files: 2"));

    let diff = bbrs().args(["sandbox", "diff"]).arg(&root).output().unwrap();
    assert!(diff.status.success(), "{}", String::from_utf8_lossy(&diff.stderr));
    let diff_stdout = String::from_utf8_lossy(&diff.stdout);
    assert!(diff_stdout.contains("-old"));
    assert!(diff_stdout.contains("+new"));

    let verify = bbrs()
        .args(["sandbox", "verify"])
        .arg(&root)
        .arg("--")
        .arg(env!("CARGO_BIN_EXE_bbrs"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(verify.status.success(), "{}", String::from_utf8_lossy(&verify.stderr));

    let apply = bbrs()
        .args(["sandbox", "apply"])
        .arg(&root)
        .arg("src/lib.txt")
        .output()
        .unwrap();
    assert!(apply.status.success(), "{}", String::from_utf8_lossy(&apply.stderr));
    assert_eq!(fs::read_to_string(source.join("src/lib.txt")).unwrap(), "new\n");
    assert!(!source.join("created.txt").exists());

    let discard = bbrs().args(["sandbox", "discard"]).arg(&root).output().unwrap();
    assert!(discard.status.success(), "{}", String::from_utf8_lossy(&discard.stderr));
    assert!(!root.exists());
}
