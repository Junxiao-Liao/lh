mod action;
mod audit;
mod classify;
mod decisions;
mod error;
mod gate;
mod grant_rules;
mod grants;
mod path_resolution;
mod path_scope;
mod policy;
mod prompt;
mod strings;

pub(in crate::tools::approval) use classify::{
    command_tokens, pwsh_static_gate, pwsh_tokens, shell_kind, static_gate, static_gate_rules,
};
pub(in crate::tools::approval) use grant_rules::{grant_key, grant_matching};
pub(in crate::tools::approval) use policy::{child_policy, mode, mode_transform, prepare, verdict};
pub(in crate::tools::approval) use prompt::{
    answerer, approver, decision_reviewer, model_reviewer, prompt_flow, review_loop, review_prompt,
    review_retry, reviewer, reviewer_keys,
};

pub(crate) use action::program_command_line;
pub use action::{
    Action, CommandAction, DynamicWorkflowFanoutAction, DynamicWorkflowScriptAction, EgressAction,
    ExecutionLocation, McpToolCallAction, MemoryWriteAction, PathReadAction, PathWriteAction,
    SubagentSpawnAction, SubagentWriteAction,
};
pub use answerer::{Answer, AnswerError, Answerer, ApprovalPrompt, UnavailableAnswerer};
pub(crate) use approver::Approver;
pub use child_policy::ToolPolicy;
pub use decision_reviewer::DecisionReviewer;
pub use error::{ApprovalError, ProjectGrantError};
pub(crate) use gate::ApprovalGate;
pub use grant_key::GrantRecord;
pub use grants::{GrantColumns, GrantId, GrantKind, GrantRow, ProjectGrantStore, SessionGrants};
pub use mode::{ApprovalMode, ApprovalModeKey};
pub use model_reviewer::ModelReviewer;
pub(crate) use path_resolution::resolve as resolve_path;
pub use reviewer::{FailClosedReviewer, ReviewError, ReviewRequest, Reviewer};
pub use reviewer_keys::{ReviewerEffortKey, ReviewerModelKey};

#[cfg(feature = "sandbox")]
pub(crate) use grant_key::GrantKey;
#[cfg(feature = "sandbox")]
pub(crate) use verdict::AllowBasis;
pub use verdict::{Decision, GrantScope, StoredGrantScope, Verdict, VerdictKind};

pub(crate) use decisions::register as register_decisions;
pub(crate) use grants::register_session;

pub(crate) fn register_project(set: &mut toasty::ModelSet) {
    grants::register_project(set);
}

use crate::configuration::KeyEntry;

pub(crate) fn config_keys() -> Vec<KeyEntry> {
    let mut keys = mode::config_keys();
    keys.extend(reviewer_keys::config_keys());
    keys
}
