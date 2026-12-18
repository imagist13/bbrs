use bbrs_config::config::app_config_dir;
use tempfile::tempdir;

#[test]
fn explicit_config_directory_overrides_the_platform_default() {
    let directory = tempdir().expect("temp directory");
    let expected = directory.path().canonicalize().expect("canonical path");
    let previous = std::env::var_os("BBRS_CONFIG_DIR");
    unsafe {
        std::env::set_var("BBRS_CONFIG_DIR", &expected);
    }

    let resolved = app_config_dir().expect("resolved config directory");

    unsafe {
        match previous {
            Some(value) => std::env::set_var("BBRS_CONFIG_DIR", value),
            None => std::env::remove_var("BBRS_CONFIG_DIR"),
        }
    }

    assert_eq!(resolved, expected);
}
