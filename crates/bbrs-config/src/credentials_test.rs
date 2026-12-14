use super::{CredentialError, api_key_account, set_api_key};

#[test]
fn credential_account_is_scoped_to_profile() {
    assert_eq!(api_key_account("deepseek"), "api-key:profile:deepseek");
    assert_eq!(api_key_account("openai"), "api-key:profile:openai");
}

#[test]
fn rejects_invalid_profile_names_before_touching_keyring() {
    let result = set_api_key("../OpenAI", "secret");
    assert!(matches!(result, Err(CredentialError::InvalidProfile(_))));
}

#[test]
fn rejects_empty_secrets_before_touching_keyring() {
    let result = set_api_key("deepseek", "   ");
    assert!(matches!(result, Err(CredentialError::EmptySecret)));
}
