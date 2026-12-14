use keyring::{Entry, Error as KeyringError};

const SERVICE_NAME: &str = "bbrs";

#[derive(Debug, thiserror::Error)]
pub enum CredentialError {
    #[error("API key must not be empty")]
    EmptySecret,
    #[error("invalid credential profile name: {0}")]
    InvalidProfile(String),
    #[error("credential store error: {0}")]
    Store(#[from] KeyringError),
}

pub fn api_key_account(profile: &str) -> String {
    format!("api-key:profile:{profile}")
}

pub fn set_api_key(profile: &str, secret: &str) -> Result<(), CredentialError> {
    validate_profile(profile)?;
    if secret.trim().is_empty() {
        return Err(CredentialError::EmptySecret);
    }

    Entry::new(SERVICE_NAME, &api_key_account(profile))?.set_password(secret)?;
    Ok(())
}

pub fn get_api_key(profile: &str) -> Result<Option<String>, CredentialError> {
    validate_profile(profile)?;
    match Entry::new(SERVICE_NAME, &api_key_account(profile))?.get_password() {
        Ok(secret) => Ok(Some(secret)),
        Err(KeyringError::NoEntry) => Ok(None),
        Err(error) => Err(CredentialError::Store(error)),
    }
}

pub fn remove_api_key(profile: &str) -> Result<bool, CredentialError> {
    validate_profile(profile)?;
    match Entry::new(SERVICE_NAME, &api_key_account(profile))?.delete_credential() {
        Ok(()) => Ok(true),
        Err(KeyringError::NoEntry) => Ok(false),
        Err(error) => Err(CredentialError::Store(error)),
    }
}

fn validate_profile(profile: &str) -> Result<(), CredentialError> {
    let valid = !profile.is_empty()
        && profile.len() <= 64
        && profile
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.'));
    if valid {
        Ok(())
    } else {
        Err(CredentialError::InvalidProfile(profile.to_string()))
    }
}

#[cfg(test)]
#[path = "credentials_test.rs"]
mod credentials_test;
