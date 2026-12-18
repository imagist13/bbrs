use std::collections::BTreeSet;

use bbrs_tools::registry::ToolRegistry;

use super::profile::{CODING_TOOLS, READ_ONLY_TOOLS, ToolProfile};
use crate::tool_policy::ToolPolicy;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ToolExposure {
    pub advertised: BTreeSet<String>,
    pub deferred: BTreeSet<String>,
    pub hidden: BTreeSet<String>,
}

pub(crate) fn resolve_tool_exposure(
    registry: &ToolRegistry,
    profile: ToolProfile,
    base_policy: &ToolPolicy,
    plan_active: bool,
    supports_images: bool,
    active_tools: &BTreeSet<String>,
    background_jobs: &BTreeSet<String>,
) -> ToolExposure {
    let profile = if plan_active { ToolProfile::ReadOnly } else { profile };
    let policy = profile.effective_policy(base_policy);
    let mut exposure = ToolExposure::default();

    for name in registry.tool_names() {
        let tool = registry.get(&name);
        let deferred = tool.is_some_and(|tool| tool.is_deferred());
        let available = policy.allows(&name)
            && (!tool.is_some_and(|tool| tool.requires_image_input()) || supports_images)
            && profile_allows(profile, &name, plan_active, active_tools, background_jobs, deferred);
        if available {
            exposure.advertised.insert(name);
        } else if deferred {
            exposure.deferred.insert(name);
        } else {
            exposure.hidden.insert(name);
        }
    }
    exposure
}

fn profile_allows(
    profile: ToolProfile,
    name: &str,
    plan_active: bool,
    active_tools: &BTreeSet<String>,
    _background_jobs: &BTreeSet<String>,
    deferred: bool,
) -> bool {
    match profile {
        ToolProfile::Full => {
            if deferred {
                active_tools.contains(name)
            } else {
                true
            }
        }
        ToolProfile::Coding => {
            CODING_TOOLS.contains(&name)
                || (name == "ViewImage")
                || (name == "EnterPlanMode")
                || active_tools.contains(name)
                // Keep the coding tool set stable across turns. Adding these
                // controls after a background command starts changes the
                // provider tool prefix and invalidates the prompt cache.
                || matches!(name, "ExecOutput" | "ExecStop")
        }
        ToolProfile::ReadOnly => {
            READ_ONLY_TOOLS.contains(&name) || name == "ViewImage" || (plan_active && name == "ExitPlanMode")
        }
    }
}
