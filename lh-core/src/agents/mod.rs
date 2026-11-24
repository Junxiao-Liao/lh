pub mod external;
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

pub use backend::{
    BUILTIN_BACKEND, BackendName, BackendResolutionError, DelegationBackend, ResolvedTarget,
    default_backend_name, resolve_backend, resolve_named_backend, resolve_target,
};
pub use catalog::{
    AgentDefinition, CatalogEntry, DelegationCatalog, EXPLORE, GENERAL, OtherBackendSummary,
    all_catalog_entries, builtin, catalog, catalog_entries, parent_catalog,
};
pub use child_spawner::{
    ChildCompletion, ChildRunResult, ChildSpawnError, ChildSpawnOutcome, ChildSpawnRequest,
    ChildSpawner,
};
pub use error::AgentsError;
pub use external::ExternalEntry;
pub use policy::{POLICY_REVISION, tool_policy};
pub use prompts::prompt_for;
pub use spawn_approval::{SpawnApprover, SpawnFailure};
pub use spawn_resolution::{
    ResolvedModel, configured_model, enabled, resolve_model, resolve_with_default,
};
pub use store::{ChildRunRecord, ChildRuns};
pub use subagent_tool::SubagentTool;
pub use subtask_report::{
    SubtaskReport, payload_subtask_report, render_subtask_report, subtask_report_payload,
};

pub(crate) use orm::register;