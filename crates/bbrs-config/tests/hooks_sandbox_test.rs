use bbrs_config::hooks::{HookDef, HookEngine, HooksConfig};
use serde_json::json;

fn hook(name: &str, command: &str, timeout_ms: u64) -> HookDef {
    HookDef {
        name: name.to_string(),
        tool_match: Vec::new(),
        file_match: Vec::new(),
        command: command.to_string(),
        timeout_ms,
    }
}

#[tokio::test]
async fn hook_executes_in_sandbox_with_tool_environment() {
    let workspace = tempfile::tempdir().unwrap();
    #[cfg(windows)]
    let command = "Write-Output $env:TOOL_NAME";
    #[cfg(not(windows))]
    let command = "printf '%s' \"$TOOL_NAME\"";
    let engine = HookEngine::new(
        HooksConfig {
            pre_tool_use: Vec::new(),
            post_tool_use: vec![hook("env_probe", command, 5_000)],
            stop: Vec::new(),
        },
        workspace.path().to_path_buf(),
    );

    let messages = engine.run_post_tool_use("sandboxed_hook_tool", &json!({}), "").await;
    assert!(
        messages.iter().any(|message| message.contains("sandboxed_hook_tool")),
        "hook messages were: {messages:?}"
    );
}

#[tokio::test]
async fn hook_timeout_stops_sandboxed_process() {
    let workspace = tempfile::tempdir().unwrap();
    #[cfg(windows)]
    let command = "Start-Sleep -Seconds 5";
    #[cfg(not(windows))]
    let command = "sleep 5";
    let engine = HookEngine::new(
        HooksConfig {
            pre_tool_use: vec![hook("timeout_probe", command, 250)],
            post_tool_use: Vec::new(),
            stop: Vec::new(),
        },
        workspace.path().to_path_buf(),
    );

    let error = engine
        .run_pre_tool_use("sandboxed_hook_tool", &json!({}))
        .await
        .expect_err("the hook should time out");
    assert!(error.to_string().contains("timed out"), "{error}");
}
