pub mod keys;

mod backend;
mod catalog;
mod child_spawner;
mod error;
mod orm;
mod policy;
mod prompts;
mod spawn_approval;
mod spawn_resolution;
mod store;
mod strings;
mod subagent_tool;
mod subtask_report;

pub use backend::{BUILTIN_BACKEND, resolve_agent};
pub use catalog::{AgentDefinition, CatalogEntry, builtin, catalog_entries};
pub use child_spawner::{
    ChildCancelScope, ChildCompletion, ChildInspection, ChildRunResult, ChildSpawnError,
    ChildSpawnOutcome, ChildSpawnRequest, ChildSpawner, ChildToolCallSnapshot,
};
pub use error::AgentsError;
pub use policy::tool_policy;
pub use prompts::prompt_for;
pub use spawn_approval::SpawnApprover;
pub use spawn_resolution::{
    configured_effort, configured_effort_override, configured_model, resolve_with_default,
};
pub use store::{ChildRunRecord, ChildRuns};
pub use subagent_tool::SubagentTool;
pub use subtask_report::{
    SubtaskReport, payload_subtask_report, render_subtask_report, subtask_report_payload,
};

pub(crate) use orm::register;
