use bbrs_agent::execution::{
    ModelRequestKind, RunBudget, RunPhase, RunState, StallNotice, ToolCallRecord, ToolResultRecord,
};
use bbrs_types::tool::{ReadObservation, ToolResultSemantics};

fn budget() -> RunBudget {
    RunBudget {
        max_model_requests: Some(20),
        finalization_reserve: 0,
        max_consecutive_failed_rounds: 3,
        max_consecutive_malformed_rounds: 3,
        stall_after_rounds: 2,
        input_token_budget: 8_000,
    }
}

fn observation(version: &str, start_line: usize, end_line: usize) -> ReadObservation {
    ReadObservation {
        path: "src/lib.rs".to_string(),
        file_version: version.to_string(),
        start_line,
        end_line,
        total_lines: 100,
        artifact_id: Some(format!("artifact:{version}:{start_line}:{end_line}")),
    }
}

fn commit_read(state: &mut RunState, call_id: &str, observation: ReadObservation) -> Option<StallNotice> {
    state
        .begin_model_request(ModelRequestKind::Normal)
        .expect("begin model request");
    state
        .begin_tool_round(vec![ToolCallRecord::new(
            call_id.to_string(),
            "Read".to_string(),
            serde_json::json!({"file_path": "src/lib.rs"}),
        )])
        .expect("begin tool round");
    let transition = state
        .commit_tool_round(vec![ToolResultRecord {
            call_id: call_id.to_string(),
            semantics: ToolResultSemantics::NewEvidence,
            artifact: None,
            uncertain: false,
            malformed: false,
            observation: Some(observation),
        }])
        .expect("commit tool round");
    match transition {
        bbrs_agent::execution::RoundTransition::Continue { stall_notice } => stall_notice,
        bbrs_agent::execution::RoundTransition::Stop { .. } => panic!("unexpected stop"),
    }
}

fn last_semantics(state: &RunState) -> ToolResultSemantics {
    state.completed_results.last().expect("completed result").semantics
}

#[test]
fn overlapping_ranges_do_not_count_as_new_evidence() {
    let mut state = RunState::new("run", "turn", budget());
    commit_read(&mut state, "read-1", observation("v1", 380, 630));
    assert_eq!(last_semantics(&state), ToolResultSemantics::NewEvidence);

    commit_read(&mut state, "read-2", observation("v1", 380, 520));
    assert_eq!(last_semantics(&state), ToolResultSemantics::NoChange);

    commit_read(&mut state, "read-3", observation("v1", 500, 700));
    assert_eq!(last_semantics(&state), ToolResultSemantics::NewEvidence);

    commit_read(&mut state, "read-4", observation("v1", 380, 700));
    assert_eq!(last_semantics(&state), ToolResultSemantics::NoChange);
}

#[test]
fn a_new_file_version_starts_fresh_coverage() {
    let mut state = RunState::new("run", "turn", budget());
    commit_read(&mut state, "read-v1", observation("v1", 1, 100));
    commit_read(&mut state, "read-duplicate", observation("v1", 1, 100));
    assert_eq!(last_semantics(&state), ToolResultSemantics::NoChange);

    commit_read(&mut state, "read-v2", observation("v2", 1, 100));
    assert_eq!(last_semantics(&state), ToolResultSemantics::NewEvidence);
}

#[test]
fn repeated_overlap_escalates_per_file_and_resets_after_new_evidence() {
    let mut state = RunState::new("run", "turn", budget());
    commit_read(&mut state, "initial", observation("v1", 380, 630));
    assert!(commit_read(&mut state, "low-1", observation("v1", 380, 500)).is_none());
    let level_one = commit_read(&mut state, "low-2", observation("v1", 400, 520)).expect("level one");
    assert_eq!(level_one.level, 1);
    assert_eq!(level_one.path, "src/lib.rs");
    assert!(level_one.recent_overlap_percent >= 60);

    let level_two = commit_read(&mut state, "low-3", observation("v1", 420, 540)).expect("level two");
    assert_eq!(level_two.level, 2);
    assert_eq!(
        state.restricted_read_versions().get("src/lib.rs").map(String::as_str),
        Some("v1")
    );

    let level_three = commit_read(&mut state, "low-4", observation("v1", 440, 560)).expect("level three");
    assert_eq!(level_three.level, 3);

    commit_read(&mut state, "new-range", observation("v1", 631, 700));
    assert!(state.restricted_read_versions().is_empty());
    assert_eq!(state.phase, RunPhase::AwaitingModel);
}
