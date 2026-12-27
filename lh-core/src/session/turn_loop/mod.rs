mod assembly;
mod compaction;
mod completed_turn;
mod context;
mod error;
mod interrupt;
mod orchestration;
mod runner;
mod runner_reconcile;
mod step;
mod strings;
mod submit;

#[cfg(feature = "sandbox")]
pub(in crate::session::turn_loop) use assembly::sandbox_grants;
pub(in crate::session::turn_loop) use assembly::{
    context_cache, context_entries, engine, execution_backend, plan_updates, request_assembly,
    system_prefix, tool_wiring,
};
pub(in crate::session::turn_loop) use compaction::{compaction_pass, compaction_plan, recovery};
pub(in crate::session::turn_loop) use orchestration::{
    delegation, goal, hooks, side_request, subtask,
};
pub(in crate::session::turn_loop) use step as turn_step;

pub use compaction_pass::CompactionOutcome;
pub use completed_turn::CompletedTurn;
pub use delegation::DynamicWorkflowRequest;
pub use engine::{ExtensionRequest, NativeDelegation, SessionCapabilities};
pub use error::TurnLoopError;
pub use interrupt::Interrupt;
pub(crate) use interrupt::InterruptSignal;
pub use runner::SessionRunner;
pub use side_request::SideAnswer;
pub use submit::SubmitHandle;
pub use subtask::{SubtaskOutcome, SubtaskRequest};

pub(crate) use crate::session::ChildDatabaseOpeners;

pub(crate) use context::register;
pub(crate) use engine::{ChildContext, SessionAssembleRequest, SessionEngine};
