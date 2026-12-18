//! Context window reservation shared by compaction and request projection.

use bbrs_config::compact::CompactConfig;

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

/// Working-set budget used by projection before the hard context limit is
/// reached. Externalizing old result bodies here keeps accumulated input
/// tokens bounded without changing the model's hard safety limit.
pub(crate) fn working_set_budget(config: &CompactConfig) -> u64 {
    let pct = u64::from(config.working_set_pct.clamp(1, 100));
    available_input_budget(config).saturating_mul(pct) / 100
}

/// Soft threshold used by the LLM-backed compaction pass.
pub(crate) fn soft_threshold(config: &CompactConfig) -> u64 {
    available_input_budget(config).saturating_mul(70) / 100
}

#[cfg(test)]
#[path = "pressure_test.rs"]
mod pressure_test;
