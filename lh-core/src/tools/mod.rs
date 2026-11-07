mod approval;
mod bash;
mod output_bounds;
mod output_spool;
mod output_tail;
mod strings;
mod tool;
mod tool_call_payload;
mod tool_result;
mod tool_result_payload;
mod tool_result_rendering;
mod tool_result_status;

pub use approval::{
    Action, AllowBasis, Answer, AnswerError, Answerer, ApprovalGate, ApprovalPrompt, CommandAction,
    Decision, EgressAction, ExecutionLocation, FailClosedReviewer, GrantKey, GrantRecord,
    GrantScope, PathReadAction, ProjectGrantError, ProjectGrantStore, ReviewError, ReviewRequest,
    Reviewer, StoredGrantScope, UnavailableAnswerer, Verdict, VerdictKind,
};
pub use bash::{BashTool, DEFAULT_TIMEOUT_SECONDS};
pub use output_bounds::{BoundedOutput, DEFAULT_OUTPUT_LIMITS, OutputLimits, bound_output};
pub use output_spool::OutputSpool;
pub use output_tail::OutputTail;
pub use tool::{Tool, ToolCallContext, ToolRegistry, lost_tool_result};
pub use tool_call_payload::{payload_tool_call, tool_call_payload};
pub use tool_result::{
    EffectOutcome, ExecutionOutcome, Omission, OutputFileReference, ReachedLimit, Termination,
    ToolResult,
};
pub use tool_result_payload::{payload_tool_result, tool_result_payload};
pub use tool_result_rendering::render_tool_result;
