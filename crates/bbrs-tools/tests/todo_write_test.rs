use bbrs_tools::Tool;
use bbrs_tools::todo::TodoWriteTool;
use bbrs_types::tool::ToolResultSemantics;
use serde_json::json;

#[tokio::test]
async fn todo_write_publishes_complete_plan_and_renders_statuses() {
    let tool = TodoWriteTool::new();
    let input = json!({
        "todos": [
            {"content": "Inspect the current implementation", "status": "completed"},
            {"content": "Apply the fix", "status": "in_progress", "active_form": "Applying the fix"},
            {"content": "Run focused verification", "status": "pending"}
        ]
    });

    let result = tool.execute(input.clone()).await;

    assert!(!result.is_error, "{}", result.content);
    assert!(result.content.contains("[>] Applying the fix"));
    assert!(result.content.contains("[ ] Run focused verification"));
    assert_eq!(
        tool.result_semantics(&input, &result),
        ToolResultSemantics::StateChanged
    );
}

#[tokio::test]
async fn todo_write_rejects_ambiguous_in_progress_state() {
    let tool = TodoWriteTool::new();
    let result = tool
        .execute(json!({
            "todos": [
                {"content": "First", "status": "in_progress"},
                {"content": "Second", "status": "in_progress"}
            ]
        }))
        .await;

    assert!(result.is_error);
    assert!(result.content.contains("At most one"));
}
