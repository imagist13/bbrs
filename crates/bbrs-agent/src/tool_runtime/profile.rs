use std::str::FromStr;

use crate::tool_policy::ToolPolicy;

pub const CODING_TOOLS: &[&str] = &["Read", "Write", "Edit", "ExecCommand", "Grep", "Glob", "TodoWrite"];
pub const READ_ONLY_TOOLS: &[&str] = &["Read", "Grep", "Glob", "TodoWrite"];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ToolProfile {
    Coding,
    ReadOnly,
    #[default]
    Full,
}

impl ToolProfile {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "coding" => Some(Self::Coding),
            "readonly" | "read-only" => Some(Self::ReadOnly),
            "full" => Some(Self::Full),
            _ => None,
        }
    }

    pub(crate) fn effective_policy(self, base: &ToolPolicy) -> ToolPolicy {
        let names: Option<Vec<&str>> = match self {
            Self::Full => None,
            Self::Coding => Some(
                CODING_TOOLS
                    .iter()
                    .copied()
                    .chain(["ViewImage", "ExecOutput", "ExecStop", "EnterPlanMode", "ExitPlanMode"])
                    .collect(),
            ),
            Self::ReadOnly => Some(
                READ_ONLY_TOOLS
                    .iter()
                    .copied()
                    .chain(["ViewImage", "ExitPlanMode"])
                    .collect(),
            ),
        };
        let Some(names) = names else {
            return base.clone();
        };
        ToolPolicy::allow_only(names.into_iter().filter(|name| base.allows(name)))
    }
}

impl FromStr for ToolProfile {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value).ok_or(())
    }
}
