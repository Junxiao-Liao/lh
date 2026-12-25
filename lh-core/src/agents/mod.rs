pub(crate) mod keys;

mod backend;
mod catalog;
mod child_notices;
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

pub(crate) use backend::{BUILTIN_BACKEND, resolve_agent};
pub(crate) use catalog::{AgentDefinition, builtin};
pub use catalog::{CatalogEntry, catalog_entries};
pub(crate) use child_notices::{
    cancelled_by_user_notice, child_notice, interrupted_by_session_close_notice, resume_hint,
};
pub use child_spawner::{
    ChildCancelScope, ChildCompletion, ChildInspection, ChildRunResult, ChildSpawnError,
    ChildSpawnOutcome, ChildSpawnRequest, ChildSpawner, ChildToolCallSnapshot,
};
pub use error::AgentsError;
pub(crate) use policy::tool_policy;
pub(crate) use prompts::prompt_for;
pub(crate) use spawn_approval::{SpawnApprovalRequest, SpawnApprover};
pub use spawn_resolution::{configured_effort, configured_model};
pub(crate) use spawn_resolution::{configured_effort_override, resolve_with_default};
pub(crate) use store::{ChildEndUpdate, ChildRunRecord, ChildRuns};
pub(crate) use subagent_tool::SubagentTool;
pub use subtask_report::{SubtaskReport, payload_subtask_report, render_subtask_report};
pub(crate) use subtask_report::{subtask_report_for_model, subtask_report_payload};

pub(crate) use orm::register;
