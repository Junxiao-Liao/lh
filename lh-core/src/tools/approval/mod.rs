mod action;
mod answerer;
mod approver;
mod audit;
mod auto_study;
mod child_policy;
mod command_tokens;
mod decision_reviewer;
mod decisions;
mod error;
mod gate;
mod grant_key;
mod grant_matching;
mod grants;
mod mode;
mod mode_transform;
mod model_reviewer;
mod path_resolution;
mod path_scope;
mod policy;
mod prepare;
mod prompt_flow;
mod pwsh_static_gate;
mod pwsh_tokens;
mod review_loop;
mod review_prompt;
mod review_retry;
mod reviewer;
mod reviewer_keys;
mod shell_kind;
mod static_gate;
mod static_gate_rules;
mod strings;
mod verdict;

pub use action::{
    Action, CommandAction, DynamicWorkflowFanoutAction, DynamicWorkflowScriptAction, EgressAction,
    ExecutionLocation, MemoryWriteAction, PathReadAction, PathWriteAction, SubagentSpawnAction,
    SubagentWriteAction,
};
pub use answerer::{Answer, AnswerError, Answerer, ApprovalPrompt, UnavailableAnswerer};
pub use approver::Approver;
pub use auto_study::{AutoStudy, AutoStudyError, AutoStudyStore};
pub use child_policy::ToolPolicy;
pub use decision_reviewer::DecisionReviewer;
pub use error::{ApprovalError, ProjectGrantError};
pub use gate::ApprovalGate;
pub use grant_key::GrantRecord;
pub use grants::{GrantColumns, GrantId, GrantKind, GrantRow, ProjectGrantStore, SessionGrants};
pub use mode::{ApprovalMode, ApprovalModeKey};
pub use model_reviewer::ModelReviewer;
pub use path_resolution::resolve as resolve_path;
pub use reviewer::{FailClosedReviewer, ReviewError, ReviewRequest, Reviewer};
pub use reviewer_keys::{ReviewerEffortKey, ReviewerModelKey};

#[cfg(feature = "sandbox")]
pub use grant_key::GrantKey;
#[cfg(feature = "sandbox")]
pub use verdict::AllowBasis;
pub use verdict::{Decision, GrantScope, StoredGrantScope, Verdict, VerdictKind};

pub(crate) use decisions::register as register_decisions;
pub(crate) use grants::register_session;

pub(crate) fn register_project(set: &mut toasty::ModelSet) {
    grants::register_project(set);
    auto_study::register(set);
}

use crate::configuration::KeyEntry;

pub fn config_keys() -> Vec<KeyEntry> {
    let mut keys = mode::config_keys();
    keys.extend(reviewer_keys::config_keys());
    keys
}
