use bbrs_config::compat::{ProviderCompat, SamplingCompat};
use bbrs_config::config::ConfigFile;

#[test]
fn project_sampling_config_round_trips_and_old_configs_keep_omitted_defaults() {
    let configured: ConfigFile = toml::from_str(
        r#"
[default]
temperature = 0.9
top_p = 1.0
"#,
    )
    .expect("parse sampling config");
    assert_eq!(configured.default.temperature, Some(0.9));
    assert_eq!(configured.default.top_p, Some(1.0));

    let legacy: ConfigFile = toml::from_str("[default]\nprovider = \"anthropic\"\n").expect("parse legacy config");
    assert_eq!(legacy.default.temperature, None);
    assert_eq!(legacy.default.top_p, None);
}

#[test]
fn sampling_compat_merges_user_values_over_defaults() {
    let defaults = ProviderCompat::anthropic_defaults();
    let user = ProviderCompat {
        sampling: SamplingCompat {
            temperature: Some(0.8),
            top_p: Some(0.95),
        },
        ..ProviderCompat::default()
    };
    let merged = ProviderCompat::merge(defaults, user);

    assert_eq!(merged.sampling.temperature, Some(0.8));
    assert_eq!(merged.sampling.top_p, Some(0.95));
    merged.validate_sampling().expect("valid sampling");
}

#[test]
fn invalid_sampling_values_are_rejected_before_provider_calls() {
    let invalid_temperature = ProviderCompat {
        sampling: SamplingCompat {
            temperature: Some(2.1),
            top_p: None,
        },
        ..ProviderCompat::default()
    };
    assert!(invalid_temperature.validate_sampling().is_err());

    let invalid_top_p = ProviderCompat {
        sampling: SamplingCompat {
            temperature: Some(0.9),
            top_p: Some(0.0),
        },
        ..ProviderCompat::default()
    };
    assert!(invalid_top_p.validate_sampling().is_err());
}
