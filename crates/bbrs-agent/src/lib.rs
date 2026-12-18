// Core agent infrastructure: engine, session, orchestration, output sinks.

pub mod agents_md;
pub mod bootstrap;
pub mod cache_diagnostics;
pub mod commands;
pub mod compact;
pub mod confirm;
pub mod context;
pub mod context_usage;
mod edit_journal;
pub mod engine;
pub mod error;
pub mod execution;
mod memory_context;
pub mod orchestration;
pub mod output;
pub mod plan;
mod safety;
pub mod session;
pub mod skill_tool;
pub mod spawn_tool;
pub mod spawner;
mod stream;
mod tool_call;
pub mod tool_policy;
mod tool_runtime;
pub use tool_runtime::ToolProfile;
mod turn;
pub mod vcr;

// Re-export the skills crate so existing callers (bbrs-cli, tests) can use
// `bbrs_agent::skills::` without changing their import paths.
pub use bbrs_skills as skills;
