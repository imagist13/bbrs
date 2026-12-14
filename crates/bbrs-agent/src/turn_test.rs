use super::*;

impl TurnGuards {
    pub(crate) fn tool_call_failure_count(&self) -> usize {
        self.tool_call_failures.count()
    }

    pub(crate) fn all_error_tool_round_count(&self) -> usize {
        self.all_error_tool_rounds.count()
    }
}
