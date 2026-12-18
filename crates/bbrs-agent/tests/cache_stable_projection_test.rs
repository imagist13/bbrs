use bbrs_agent::execution::{ArtifactStore, ContextPolicy, ExecutionLog, ProjectionLimits, project};
use bbrs_types::message::{ContentBlock, Message, Role};
use serde_json::json;

fn append_evidence(log: &mut ExecutionLog, artifacts: &mut ArtifactStore, index: usize, content: &str) {
    let call_id = format!("call-{index}");
    log.append_message(
        Message::now(
            Role::Assistant,
            vec![ContentBlock::ToolUse {
                id: call_id.clone(),
                name: "Read".to_string(),
                input: json!({"file_path": format!("file-{index}.rs")}),
                extra: None,
            }],
        ),
        artifacts,
    );
    log.append_message(
        Message::now(
            Role::User,
            vec![ContentBlock::ToolResult {
                tool_use_id: call_id,
                content: content.to_string(),
                is_error: false,
            }],
        ),
        artifacts,
    );
}

#[test]
fn evidence_stays_visible_while_it_fits_even_beyond_micro_keep_recent() {
    let mut log = ExecutionLog::default();
    let mut artifacts = ArtifactStore::default();
    log.append_message(
        Message::now(
            Role::User,
            vec![ContentBlock::Text {
                text: "inspect files".to_string(),
            }],
        ),
        &mut artifacts,
    );
    append_evidence(&mut log, &mut artifacts, 0, "first complete evidence");
    append_evidence(&mut log, &mut artifacts, 1, "second complete evidence");

    let projected = project(
        &log,
        &artifacts,
        &ContextPolicy::default(),
        ProjectionLimits {
            input_budget_tokens: 100_000,
            working_set_budget_tokens: 100_000,
            keep_recent_results: 1,
            cache_stable: true,
        },
    );

    assert!(projected.newly_externalized.is_empty());
    let text = serde_json::to_string(&projected.messages).expect("projection");
    assert!(text.contains("first complete evidence"));
    assert!(text.contains("second complete evidence"));
}

#[test]
fn pressure_eviction_creates_headroom_instead_of_rewriting_every_turn() {
    let mut log = ExecutionLog::default();
    let mut artifacts = ArtifactStore::default();
    let mut policy = ContextPolicy::default();
    log.append_message(
        Message::now(
            Role::User,
            vec![ContentBlock::Text {
                text: "retain evidence".to_string(),
            }],
        ),
        &mut artifacts,
    );
    for index in 0..4 {
        append_evidence(&mut log, &mut artifacts, index, &"a".repeat(4_000));
    }
    let limits = ProjectionLimits {
        input_budget_tokens: 100_000,
        working_set_budget_tokens: 2_200,
        keep_recent_results: 1,
        cache_stable: true,
    };
    let first = project(&log, &artifacts, &policy, limits);
    assert!(!first.newly_externalized.is_empty());
    for eviction in &first.newly_externalized {
        policy
            .invalidated_artifacts
            .insert(format!("{}@{}", eviction.tool_use_id, eviction.artifact.id));
    }

    append_evidence(&mut log, &mut artifacts, 4, &"b".repeat(4_000));
    let second = project(&log, &artifacts, &policy, limits);

    assert!(
        second.newly_externalized.is_empty(),
        "eviction headroom must absorb at least one following evidence result"
    );
    assert!(second.estimated_tokens <= limits.working_set_budget_tokens);
}

#[test]
fn working_set_evicts_results_without_dropping_conversation_turns() {
    let mut log = ExecutionLog::default();
    let mut artifacts = ArtifactStore::default();
    log.append_message(
        Message::now(
            Role::User,
            vec![ContentBlock::Text {
                text: "keep this request".to_string(),
            }],
        ),
        &mut artifacts,
    );
    for index in 0..4 {
        append_evidence(&mut log, &mut artifacts, index, &"a".repeat(4_000));
    }

    let projected = project(
        &log,
        &artifacts,
        &ContextPolicy::default(),
        ProjectionLimits {
            input_budget_tokens: 100_000,
            working_set_budget_tokens: 2_200,
            keep_recent_results: 1,
            cache_stable: true,
        },
    );

    assert!(!projected.newly_externalized.is_empty());
    let tool_results = projected
        .messages
        .iter()
        .flat_map(|message| &message.content)
        .filter(|block| matches!(block, ContentBlock::ToolResult { .. }))
        .count();
    assert_eq!(tool_results, 4, "working-set pressure should only externalize bodies");
    assert!(
        serde_json::to_string(&projected.messages)
            .expect("projection")
            .contains("keep this request")
    );
}
