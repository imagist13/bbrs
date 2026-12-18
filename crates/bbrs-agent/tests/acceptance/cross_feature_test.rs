// TC-AX-01: Multi-feature collaboration test (LOCAL, no LLM).
//
// Exercises memory + compression + file cache + tool description all at once.

use bbrs_agent::compact::micro::{CLEARED_TOOL_RESULT, microcompact};
use bbrs_agent::context::{SystemPromptCache, build_system_prompt};
use bbrs_config::compact::CompactConfig;
use bbrs_config::file_cache::FileCacheConfig;
use bbrs_memory::context_memory::{ContextMemory, ContextScope, ContextSource};
use bbrs_tools::Tool;
use bbrs_tools::file_cache::FileStateCache;
use bbrs_tools::read::ReadTool;
use bbrs_types::message::{ContentBlock, Message, Role};
use serde_json::json;
use std::sync::{Arc, RwLock};

#[tokio::test]
async fn tc_ax_01_multi_feature_collaboration() {
    // ── Step 1: Build keyed context sources ──
    let tmp = tempfile::TempDir::new().unwrap();
    let mut context_memory = ContextMemory::in_memory();
    context_memory
        .sync(
            vec![
                ContextSource::new(
                    "memory/MEMORY.md",
                    ContextScope::Project,
                    "- [Preferences](prefs.md) — user prefers dark theme\n",
                )
                .unwrap(),
                ContextSource::new(
                    "memory/prefs.md",
                    ContextScope::Project,
                    "The user prefers dark theme and compact layout.\n",
                )
                .unwrap(),
            ],
            0,
        )
        .unwrap();

    // ── Step 2: Context memory and tool guidance remain separate ──
    let context_baseline = context_memory.render_initial().unwrap();
    assert!(context_baseline.contains("prefs.md"));
    assert!(context_baseline.contains("dark theme"));

    let system_prompt = build_system_prompt(
        &mut SystemPromptCache::new(),
        None,
        "/tmp",
        "test-model",
        &[],
        None,
        None,
        false, // plan_mode_active = false
        false,
    );

    assert!(!system_prompt.contains("auto memory"));
    assert!(
        system_prompt.contains("# Using your tools"),
        "system prompt should contain tool usage guidance heading"
    );

    // ── Step 3: ReadTool dedup via FileStateCache ──
    let cache_config = FileCacheConfig {
        max_entries: 100,
        max_size_bytes: 25 * 1024 * 1024,
        enabled: true,
    };
    let cache = Arc::new(RwLock::new(FileStateCache::new(&cache_config)));
    let read_tool = ReadTool::new(Some(Arc::clone(&cache)));

    let test_file = tmp.path().join("test_read.txt");
    std::fs::write(&test_file, "line one\nline two\nline three\n").unwrap();

    let input = json!({ "file_path": test_file.to_str().unwrap() });

    // First read: full content
    let r1 = read_tool.execute(input.clone()).await;
    assert!(!r1.is_error, "first read should succeed");
    assert!(r1.content.contains("line one"), "first read should return file content");

    // Second read: dedup stub (file unchanged)
    let r2 = read_tool.execute(input).await;
    assert!(!r2.is_error, "second read should succeed");
    assert!(
        r2.content.contains("unchanged since last read"),
        "second read should return dedup stub, got: {}",
        r2.content
    );

    // ── Step 4: Microcompact clears old tool results ──
    let mut messages = Vec::new();
    for i in 0..8 {
        let id = format!("t{i}");
        messages.push(Message::new(
            Role::Assistant,
            vec![ContentBlock::ToolUse {
                id: id.clone(),
                name: "Read".to_string(),
                input: json!({}),
                extra: None,
            }],
        ));
        messages.push(Message::new(
            Role::User,
            vec![ContentBlock::ToolResult {
                tool_use_id: id,
                content: format!("file-content-{i}"),
                is_error: false,
            }],
        ));
    }

    let compact_config = CompactConfig {
        micro_keep_recent: 3,
        ..CompactConfig::default()
    };
    let result = microcompact(&mut messages, &compact_config);

    // Assert: microcompact cleared some old tool results
    assert!(
        result.cleared_count > 0,
        "microcompact should clear old tool results, got cleared_count={}",
        result.cleared_count
    );

    // Verify cleared results contain the placeholder
    let cleared_results: Vec<_> = messages
        .iter()
        .flat_map(|m| &m.content)
        .filter(|b| matches!(b, ContentBlock::ToolResult { content, .. } if content == CLEARED_TOOL_RESULT))
        .collect();
    assert_eq!(
        cleared_results.len(),
        result.cleared_count,
        "number of cleared placeholders should match cleared_count"
    );
}
