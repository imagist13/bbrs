use bbrs_memory::frame::WorkingView;

const WORKING_VIEW_TOKEN_BUDGET: usize = 2000;

pub(super) fn build_working_context(view: &WorkingView, warnings: &[String]) -> Option<String> {
    if warnings.is_empty() && only_repeats_current_request(view) {
        return None;
    }
    let mut context = view.render_with_budget(WORKING_VIEW_TOKEN_BUDGET);
    if !warnings.is_empty() {
        context.push_str("\nRepeated successful inspections since the last edit:\n");
        for warning in warnings {
            context.push_str("- ");
            context.push_str(warning);
            context.push('\n');
        }
        context.push_str(
            "Reuse the earlier result when it contains the fact you need. Repeat only after the file or external state changed, or after naming the specific missing fact.\n",
        );
    }
    Some(context)
}

fn only_repeats_current_request(view: &WorkingView) -> bool {
    !view.goals.is_empty()
        && view.constraints.is_empty()
        && view.plans.is_empty()
        && view.facts.is_empty()
        && view.artifacts.is_empty()
        && view.evidence.is_empty()
        && view.decisions.is_empty()
        && view.open_loops.is_empty()
        && view.hypotheses.is_empty()
        && view.next_action.is_none()
}
