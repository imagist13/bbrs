use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerificationState {
    Missing,
    Stale,
    Failed,
    Verified,
}

impl VerificationState {
    pub fn is_verified(self) -> bool {
        self == Self::Verified
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationRecord {
    pub schema_version: u32,
    pub revision: String,
    pub command: Vec<String>,
    pub exit_code: Option<i32>,
    pub success: bool,
    pub recorded_at_unix_secs: u64,
}
