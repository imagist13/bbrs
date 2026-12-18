use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::error::{ContextMemoryError, ContextMemoryResult};

pub const MAX_CONTEXT_SOURCE_BYTES: usize = 512 * 1024;
const MAX_CONTEXT_KEY_BYTES: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ContextKey(String);

impl ContextKey {
    pub fn new(value: impl Into<String>) -> ContextMemoryResult<Self> {
        let value = value.into();
        if value.trim().is_empty() || value.len() > MAX_CONTEXT_KEY_BYTES || value.chars().any(char::is_control) {
            return Err(ContextMemoryError::InvalidKey(value));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextScope {
    User,
    Project,
    Session,
}

impl ContextScope {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Project => "project",
            Self::Session => "session",
        }
    }

    pub(crate) fn parse(value: &str) -> ContextMemoryResult<Self> {
        match value {
            "user" => Ok(Self::User),
            "project" => Ok(Self::Project),
            "session" => Ok(Self::Session),
            _ => Err(ContextMemoryError::InvalidState(format!(
                "unknown context scope: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextSource {
    pub key: ContextKey,
    pub scope: ContextScope,
    pub content: String,
}

impl ContextSource {
    pub fn new(key: impl Into<String>, scope: ContextScope, content: impl Into<String>) -> ContextMemoryResult<Self> {
        let key = ContextKey::new(key)?;
        let content = content.into();
        if content.len() > MAX_CONTEXT_SOURCE_BYTES {
            return Err(ContextMemoryError::SourceTooLarge {
                key: key.as_str().to_string(),
                bytes: content.len(),
                limit: MAX_CONTEXT_SOURCE_BYTES,
            });
        }
        Ok(Self { key, scope, content })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ContextHash(String);

impl ContextHash {
    pub(crate) fn digest(content: &str) -> Self {
        let digest = Sha256::digest(content.as_bytes());
        Self(digest.iter().map(|byte| format!("{byte:02x}")).collect())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn parse(value: &str) -> ContextMemoryResult<Self> {
        if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(ContextMemoryError::InvalidState(
                "context hash must be 64 hexadecimal characters".to_string(),
            ));
        }
        Ok(Self(value.to_ascii_lowercase()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextEntry {
    pub scope: ContextScope,
    pub hash: ContextHash,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum ContextChange {
    Upsert {
        key: ContextKey,
        scope: ContextScope,
        hash: ContextHash,
    },
    Remove {
        key: ContextKey,
    },
}

impl ContextChange {
    pub fn key(&self) -> &ContextKey {
        match self {
            Self::Upsert { key, .. } | Self::Remove { key } => key,
        }
    }
}
