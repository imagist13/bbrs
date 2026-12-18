use bbrs_config::compact::CompactConfig;

use super::{available_input_budget, working_set_budget};

#[test]
fn working_set_is_fraction_of_usable_input_and_clamps_edges() {
    let mut config = CompactConfig {
        context_window: 128_000,
        output_reserve: 20_000,
        autocompact_buffer: 13_000,
        ..Default::default()
    };
    config.working_set_pct = 30;
    assert_eq!(working_set_budget(&config), available_input_budget(&config) * 30 / 100);

    config.working_set_pct = 0;
    assert_eq!(working_set_budget(&config), available_input_budget(&config) / 100);

    config.working_set_pct = 255;
    assert_eq!(working_set_budget(&config), available_input_budget(&config));
}

#[test]
fn older_config_uses_token_saving_working_set_defaults() {
    let config: CompactConfig = serde_json::from_str(r#"{"working_set_pct":45,"working_set_keep_recent":3}"#).unwrap();
    assert_eq!(config.working_set_pct, 45);
    assert_eq!(config.working_set_keep_recent, 3);

    let defaults = CompactConfig::default();
    assert_eq!(defaults.working_set_pct, 30);
    assert_eq!(defaults.working_set_keep_recent, 2);
}
