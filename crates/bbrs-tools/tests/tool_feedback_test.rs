use std::fs;

use serde_json::json;
use tempfile::tempdir;

use bbrs_tools::Tool;
use bbrs_tools::edit::EditTool;
use bbrs_tools::write::WriteTool;

#[tokio::test]
async fn edit_and_write_feed_the_actual_diff_back_to_the_model() {
    let dir = tempdir().expect("temp directory");
    let path = dir.path().join("sample.py");
    fs::write(&path, "value = 1\n").expect("seed file");

    let written = WriteTool::new(None)
        .execute_with_follow_up(json!({
            "file_path": path.to_string_lossy(),
            "content": "value = 2\n"
        }))
        .await;
    assert!(!written.result.is_error);
    assert!(written.result.content.contains("Diff for "));
    assert!(written.result.content.contains("-value = 1"));
    assert!(written.result.content.contains("+value = 2"));

    let edited = EditTool::new(None)
        .execute_with_follow_up(json!({
            "file_path": path.to_string_lossy(),
            "old_string": "value = 2",
            "new_string": "value = 3"
        }))
        .await;
    assert!(!edited.result.is_error);
    assert!(edited.result.content.contains("-value = 2"));
    assert!(edited.result.content.contains("+value = 3"));
}
