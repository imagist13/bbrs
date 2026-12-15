use bbrs_config::compact::CompactConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ContextPressure {
    Green,
    Yellow,
    Orange,
    Red,
}

/// Available input budget after output reservation and a conservative token
/// estimation safety margin.
pub(crate) fn available_input_budget(config: &CompactConfig) -> u64 {
    let mut after_output = (config.context_window as u64).saturating_sub(config.output_reserve as u64);
    if after_output == 0 && config.context_window > 0 {
        after_output = config.context_window as u64;
    }
    let percent_safety = (config.context_window / 20) as u64;
    let configured_safety = 8_000_u64.max(config.autocompact_buffer as u64).max(percent_safety);
    // Small-context models and tests cannot reserve a fixed 8K safety margin.
    let safety = configured_safety.min(after_output / 4);
    after_output.saturating_sub(safety)
}

pub(crate) fn assess(context_tokens: u64, config: &CompactConfig) -> ContextPressure {
    let budget = available_input_budget(config);
    if budget == 0 {
        return ContextPressure::Red;
    }
    let threshold = |percent: u64| budget.saturating_mul(percent) / 100;
    if context_tokens >= threshold(93) {
        ContextPressure::Red
    } else if context_tokens >= threshold(85) {
        ContextPressure::Orange
    } else if context_tokens >= threshold(70) {
        ContextPressure::Yellow
    } else {
        ContextPressure::Green
    }
}

pub(crate) fn soft_threshold(config: &CompactConfig) -> u64 {
    available_input_budget(config).saturating_mul(70) / 100
}
