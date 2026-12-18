use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // -- truncate_display -----------------------------------------------------

    #[test]
    fn truncate_display_ascii_short_unchanged() {
        assert_eq!(truncate_display("hello", 10), "hello");
    }

    #[test]
    fn truncate_display_ascii_truncated() {
        let result = truncate_display("hello world", 5);
        assert!(result.ends_with("..."));
        assert!(result.len() <= 20);
    }

    #[test]
    fn truncate_display_cjk_does_not_panic() {
        // 200 CJK chars: each is 3 bytes, so byte index 200 falls mid-character
        let cjk: String = "你好世界测试".chars().cycle().take(200).collect();
        let result = truncate_display(&cjk, 50);
        assert!(result.ends_with("..."));
    }

    #[test]
    fn truncate_display_mixed_cjk_ascii_does_not_panic() {
        let mixed = "abc你好def世界ghi测试".repeat(20);
        let result = truncate_display(&mixed, 30);
        assert!(result.ends_with("..."));
    }

    // -- truncate_result ------------------------------------------------------

    #[test]
    fn truncate_result_short_unchanged() {
        let s = "short content";
        assert_eq!(truncate_result(s, 1000), s);
    }

    #[test]
    fn truncate_result_cjk_does_not_panic() {
        let cjk: String = "这是一段较长的中文内容用于测试截断功能".repeat(50);
        let result = truncate_result(&cjk, 100);
        assert!(result.contains("truncated"));
    }

    #[test]
    fn truncate_result_mixed_cjk_ascii_does_not_panic() {
        let mixed = "Hello你好World世界Test测试".repeat(100);
        let result = truncate_result(&mixed, 200);
        assert!(result.contains("truncated"));
    }

    // -- maybe_append_deferred_hint -------------------------------------------

    #[test]
    fn deferred_hint_appended_when_required_field_missing() {
        let schema = json!({
            "type": "object",
            "properties": { "tasks": { "type": "array" } },
            "required": ["tasks"]
        });
        let input = json!({});
        let result = maybe_append_deferred_hint("Missing or invalid 'tasks' array", schema, &input);
        assert!(result.contains("Missing or invalid 'tasks' array"));
        assert!(result.contains("ToolSearch"));
    }

    #[test]
    fn deferred_hint_not_appended_when_required_fields_present() {
        let schema = json!({
            "type": "object",
            "properties": { "tasks": { "type": "array" } },
            "required": ["tasks"]
        });
        let input = json!({"tasks": [{"name": "t1", "prompt": "do x"}]});
        let result = maybe_append_deferred_hint("Some runtime error", schema, &input);
        assert_eq!(result, "Some runtime error");
        assert!(!result.contains("ToolSearch"));
    }

    #[test]
    fn deferred_hint_not_appended_when_no_required_field() {
        let schema = json!({
            "type": "object",
            "properties": {}
        });
        let input = json!({});
        let result = maybe_append_deferred_hint("some error", schema, &input);
        assert_eq!(result, "some error");
    }

    #[test]
    fn deferred_hint_not_appended_when_required_is_empty() {
        let schema = json!({
            "type": "object",
            "properties": {},
            "required": []
        });
        let input = json!({});
        let result = maybe_append_deferred_hint("some error", schema, &input);
        assert_eq!(result, "some error");
    }

    #[test]
    fn deferred_hint_appended_for_partial_missing_fields() {
        let schema = json!({
            "type": "object",
            "properties": {
                "a": { "type": "string" },
                "b": { "type": "string" }
            },
            "required": ["a", "b"]
        });
        let input = json!({"a": "present"});
        let result = maybe_append_deferred_hint("validation failed", schema, &input);
        assert!(result.contains("ToolSearch"));
    }

    // -- execute_single integration tests (deferred tool hint) ----------------

    use bbrs_tools::registry::ToolRegistry;
    use bbrs_tools::{Tool, ToolExecutionOutput};

    struct MockDeferredTool {
        schema: serde_json::Value,
    }

    #[async_trait::async_trait]
    impl Tool for MockDeferredTool {
        fn name(&self) -> &str {
            "MockDeferred"
        }
        fn description(&self) -> &str {
            "A mock deferred tool for testing"
        }
        fn input_schema(&self) -> serde_json::Value {
            self.schema.clone()
        }
        fn is_concurrency_safe(&self, _input: &serde_json::Value) -> bool {
            true
        }
        fn is_deferred(&self) -> bool {
            true
        }
        async fn execute(&self, input: serde_json::Value) -> bbrs_types::tool::ToolResult {
            if input.get("tasks").is_none() {
                return bbrs_types::tool::ToolResult {
                    content: "Missing or invalid 'tasks' array".to_string(),
                    is_error: true,
                };
            }
            bbrs_types::tool::ToolResult {
                content: "ok".to_string(),
                is_error: false,
            }
        }
        fn category(&self) -> bbrs_protocol::events::ToolCategory {
            bbrs_protocol::events::ToolCategory::Exec
        }
    }

    struct MockNonDeferredTool;

    #[async_trait::async_trait]
    impl Tool for MockNonDeferredTool {
        fn name(&self) -> &str {
            "MockNonDeferred"
        }
        fn description(&self) -> &str {
            "A mock non-deferred tool"
        }
        fn input_schema(&self) -> serde_json::Value {
            json!({
                "type": "object",
                "properties": { "cmd": { "type": "string" } },
                "required": ["cmd"]
            })
        }
        fn is_concurrency_safe(&self, _input: &serde_json::Value) -> bool {
            true
        }
        async fn execute(&self, input: serde_json::Value) -> bbrs_types::tool::ToolResult {
            if input.get("cmd").is_none() {
                return bbrs_types::tool::ToolResult {
                    content: "Missing cmd".to_string(),
                    is_error: true,
                };
            }
            bbrs_types::tool::ToolResult {
                content: "ok".to_string(),
                is_error: false,
            }
        }
        fn category(&self) -> bbrs_protocol::events::ToolCategory {
            bbrs_protocol::events::ToolCategory::Exec
        }
    }

    struct MockArtifactViewTool;

    #[async_trait::async_trait]
    impl Tool for MockArtifactViewTool {
        fn name(&self) -> &str {
            "MockArtifactView"
        }

        fn description(&self) -> &str {
            "A mock tool with a bounded model view and full retained output"
        }

        fn input_schema(&self) -> serde_json::Value {
            json!({"type": "object", "properties": {}})
        }

        fn is_concurrency_safe(&self, _input: &serde_json::Value) -> bool {
            true
        }

        async fn execute(&self, _input: serde_json::Value) -> bbrs_types::tool::ToolResult {
            bbrs_types::tool::ToolResult {
                content: "full retained output".to_string(),
                is_error: false,
            }
        }

        async fn execute_with_follow_up(&self, _input: serde_json::Value) -> ToolExecutionOutput {
            ToolExecutionOutput {
                result: bbrs_types::tool::ToolResult {
                    content: "bounded model view".to_string(),
                    is_error: false,
                },
                artifact_content: Some("full retained output".to_string()),
                follow_up_blocks: Vec::new(),
                presentations: Vec::new(),
            }
        }

        fn category(&self) -> bbrs_protocol::events::ToolCategory {
            bbrs_protocol::events::ToolCategory::Info
        }
    }

    fn make_registry_with_deferred() -> ToolRegistry {
        let mut registry = ToolRegistry::new();
        registry.register(Box::new(MockDeferredTool {
            schema: json!({
                "type": "object",
                "properties": { "tasks": { "type": "array" } },
                "required": ["tasks"]
            }),
        }));
        registry.register(Box::new(MockNonDeferredTool));
        registry
    }

    #[tokio::test]
    async fn execute_single_deferred_tool_error_missing_required_appends_hint() {
        let registry = make_registry_with_deferred();
        let call = ContentBlock::ToolUse {
            id: "call_1".into(),
            name: "MockDeferred".into(),
            input: json!({}),
            extra: None,
        };
        let execution = execute_single(&registry, &call, None, bbrs_compact::CompactLevel::Off, false, None).await;
        assert!(execution.follow_up_blocks.is_empty());
        if let ContentBlock::ToolResult { content, is_error, .. } = &execution.block {
            assert!(is_error);
            assert!(content.contains("Missing or invalid 'tasks' array"));
            assert!(content.contains("ToolSearch"));
        } else {
            panic!("expected ToolResult");
        }
    }

    #[tokio::test]
    async fn execute_single_deferred_tool_error_with_required_present_no_hint() {
        let registry = make_registry_with_deferred();
        // tasks is present but wrong type — tool still fails, but required field exists
        let call = ContentBlock::ToolUse {
            id: "call_2".into(),
            name: "MockDeferred".into(),
            input: json!({"tasks": "not_an_array"}),
            extra: None,
        };
        let execution = execute_single(&registry, &call, None, bbrs_compact::CompactLevel::Off, false, None).await;
        assert!(execution.follow_up_blocks.is_empty());
        if let ContentBlock::ToolResult { content, is_error, .. } = &execution.block {
            // Tool succeeds because input.get("tasks") is Some
            assert!(!is_error);
            assert!(!content.contains("ToolSearch"));
        } else {
            panic!("expected ToolResult");
        }
    }

    #[tokio::test]
    async fn execute_single_deferred_tool_success_no_hint() {
        let registry = make_registry_with_deferred();
        let call = ContentBlock::ToolUse {
            id: "call_3".into(),
            name: "MockDeferred".into(),
            input: json!({"tasks": [{"name": "t1", "prompt": "do x"}]}),
            extra: None,
        };
        let execution = execute_single(&registry, &call, None, bbrs_compact::CompactLevel::Off, false, None).await;
        assert!(execution.follow_up_blocks.is_empty());
        if let ContentBlock::ToolResult { content, is_error, .. } = &execution.block {
            assert!(!is_error);
            assert_eq!(content, "ok");
        } else {
            panic!("expected ToolResult");
        }
    }

    #[tokio::test]
    async fn execute_single_non_deferred_tool_error_no_hint() {
        let registry = make_registry_with_deferred();
        let call = ContentBlock::ToolUse {
            id: "call_4".into(),
            name: "MockNonDeferred".into(),
            input: json!({}),
            extra: None,
        };
        let execution = execute_single(&registry, &call, None, bbrs_compact::CompactLevel::Off, false, None).await;
        assert!(execution.follow_up_blocks.is_empty());
        if let ContentBlock::ToolResult { content, is_error, .. } = &execution.block {
            assert!(is_error);
            assert!(content.contains("Missing cmd"));
            assert!(!content.contains("ToolSearch"));
        } else {
            panic!("expected ToolResult");
        }
    }

    #[tokio::test]
    async fn execute_single_routes_bounded_view_and_full_artifact_separately() {
        let mut registry = ToolRegistry::new();
        registry.register(Box::new(MockArtifactViewTool));
        let call = ContentBlock::ToolUse {
            id: "artifact_view_1".into(),
            name: "MockArtifactView".into(),
            input: json!({}),
            extra: None,
        };
        let execution = execute_single(&registry, &call, None, bbrs_compact::CompactLevel::Off, false, None).await;
        assert_eq!(execution.artifact_content.as_deref(), Some("full retained output"));
        if let ContentBlock::ToolResult { content, .. } = &execution.block {
            assert_eq!(content, "bounded model view");
        } else {
            panic!("expected ToolResult");
        }

        let mut artifact_contents = BTreeMap::new();
        record_artifact_content(&mut artifact_contents, &execution);
        assert_eq!(
            artifact_contents.get("artifact_view_1").map(String::as_str),
            Some("full retained output")
        );
    }

    #[test]
    fn safety_guard_blocks_destructive_commands_even_with_auto_approve() {
        let confirmer = Arc::new(Mutex::new(ToolConfirmer::new(true, vec!["ExecCommand".into()])));
        let call = ContentBlock::ToolUse {
            id: "blocked_git".into(),
            name: "ExecCommand".into(),
            input: json!({"cmd": "git checkout -- tui/src/ui/App.tsx"}),
            extra: None,
        };

        let denied = confirm_call(&confirmer, &call)
            .expect("guard denial should not abort the run")
            .expect("destructive command must be denied");
        match denied {
            ContentBlock::ToolResult { content, is_error, .. } => {
                assert!(is_error);
                assert!(content.contains("bbrs safety guard"));
                assert!(content.contains("git checkout"));
            }
            _ => panic!("expected denied tool result"),
        }
    }

    struct CaptureEmitter(std::sync::Mutex<Vec<serde_json::Value>>);

    impl ProtocolEmitter for CaptureEmitter {
        fn emit(&self, event: &ProtocolEvent) -> std::io::Result<()> {
            let value = serde_json::to_value(event).map_err(|error| std::io::Error::other(error.to_string()))?;
            self.0.lock().unwrap().push(value);
            Ok(())
        }
    }

    #[tokio::test]
    async fn successful_write_emits_diff_presentation_alongside_text_result() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hello.py");
        let mut registry = ToolRegistry::new();
        registry.register(Box::new(bbrs_tools::write::WriteTool::new(None)));
        let call = ContentBlock::ToolUse {
            id: "write_1".into(),
            name: "Write".into(),
            input: json!({
                "file_path": path.to_str().unwrap(),
                "content": "print('hello')\n"
            }),
            extra: None,
        };
        let approvals = Arc::new(ToolApprovalManager::new());
        let captured = Arc::new(CaptureEmitter(std::sync::Mutex::new(Vec::new())));
        let writer: Arc<dyn ProtocolEmitter> = captured.clone();

        let outcome = execute_tool_calls_with_approval(
            &registry,
            &[call],
            &approvals,
            &writer,
            "message_1",
            true,
            &[],
            None,
            bbrs_compact::CompactLevel::Off,
            false,
            None,
        )
        .await
        .unwrap();

        assert_eq!(outcome.results.len(), 1);
        let events = captured.0.lock().unwrap();
        let result = events.iter().find(|event| event["type"] == "tool_result").unwrap();
        assert_eq!(result["output_type"], "diff");
        assert!(result["output"].as_str().unwrap().starts_with("Created "));
        assert_eq!(
            result["presentation"]["changes"][0]["hunks"][0]["lines"][0]["content"],
            "print('hello')"
        );
    }
}
