pub mod approval;
pub mod bash;
pub mod results;

mod strings;
mod tool;

pub use approval::{
    Action, AllowBasis, Answer, AnswerError, Answerer, ApprovalDecision, ApprovalDecisions,
    ApprovalError, ApprovalGate, ApprovalMode, ApprovalPrompt, CommandAction, Decision,
    EgressAction, ExecutionLocation, FailClosedReviewer, GrantColumns, GrantId, GrantKey,
    GrantKind, GrantRecord, GrantRow, GrantScope, NewApprovalDecision, PathReadAction,
    ProjectGrantError, ProjectGrantStore, ReviewError, ReviewRequest, Reviewer, SessionGrants,
    StoredGrantScope, UnavailableAnswerer, Verdict, VerdictKind,
};
pub use bash::{BashTool, DEFAULT_TIMEOUT_SECONDS};
pub use results::{
    BoundedOutput, ByteCount, DEFAULT_OUTPUT_LIMITS, EffectOutcome, ExecutionOutcome, Omission,
    OutputFile, OutputFileError, OutputFileId, OutputFileReference, OutputFiles, OutputLimits,
    OutputRecorder, OutputSpool, OutputTail, ReachedLimit, Termination, ToolResult, bound_output,
    payload_tool_call, payload_tool_result, render_tool_result, tool_call_payload,
    tool_result_payload,
};
pub use tool::{Tool, ToolCallContext, ToolRegistry, lost_tool_result};
