use std::collections::BTreeMap;

use bbrs_types::message::{ContentBlock, Message, Role};

use super::ArtifactStore;
use crate::execution::{ContextPolicy, ExecutionLog, ProjectionLimits, project};

#[test]
fn full_artifact_and_bounded_model_view_survive_projection() {
    let mut artifacts = ArtifactStore::default();
    let full = "full grep output\nsecond line that stays out of the model view";
    let view = "3 matches in 2 files\nsrc/lib.rs:12: match";
    let reference = artifacts.store_text_with_view(full, view);

    let artifact = artifacts.get(&reference.id).expect("artifact");
    assert_eq!(artifact.content, full);
    assert_eq!(artifact.model_text(), view);

    let mut log = ExecutionLog::default();
    let mut artifact_contents = BTreeMap::new();
    artifact_contents.insert("call-1".to_string(), full.to_string());
    log.append_message_with_artifacts(
        Message::now(
            Role::User,
            vec![ContentBlock::ToolResult {
                tool_use_id: "call-1".to_string(),
                content: view.to_string(),
                is_error: false,
            }],
        ),
        &mut artifacts,
        &artifact_contents,
    );

    let projected = project(
        &log,
        &artifacts,
        &ContextPolicy::default(),
        ProjectionLimits {
            input_budget_tokens: 100_000,
            working_set_budget_tokens: 100_000,
            keep_recent_results: 2,
            cache_stable: true,
        },
    );
    let projected_content = projected
        .messages
        .iter()
        .flat_map(|message| &message.content)
        .find_map(|block| match block {
            ContentBlock::ToolResult { content, .. } => Some(content.as_str()),
            _ => None,
        })
        .expect("projected tool result");
    assert_eq!(projected_content, view);
    assert_ne!(projected_content, full);
    assert_eq!(artifacts.get(&reference.id).expect("artifact").content, full);
}
