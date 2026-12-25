pub(crate) mod approval;
pub(crate) mod ask;
pub(crate) mod bash;
pub(crate) mod edit;
pub(crate) mod files;
pub(crate) mod host_processes;
pub(crate) mod memory;
pub(crate) mod plan;
pub(crate) mod read;
pub(crate) mod results;
pub(crate) mod skill;
pub(crate) mod tasks;
pub(crate) mod write;

mod strings;
mod tool;

#[cfg(feature = "sandbox")]
pub(crate) use approval::AllowBasis;
pub(crate) use approval::ApprovalGate;
pub(crate) use approval::Approver;
pub(crate) use approval::program_command_line;
pub use approval::{
    Action, Answer, AnswerError, Answerer, ApprovalError, ApprovalMode, ApprovalModeKey,
    ApprovalPrompt, CommandAction, Decision, DecisionReviewer, DynamicWorkflowFanoutAction,
    DynamicWorkflowScriptAction, EgressAction, ExecutionLocation, FailClosedReviewer, GrantColumns,
    GrantId, GrantKey, GrantKind, GrantRecord, GrantRow, GrantScope, McpToolCallAction,
    MemoryWriteAction, MemoryWriteKind, ModelReviewer, PathReadAction, PathWriteAction,
    PathWriteKind, ProjectGrantError, ProjectGrantStore, ReviewError, ReviewRequest, Reviewer,
    ReviewerEffortKey, ReviewerModelKey, SessionGrants, StoredGrantScope, SubagentSpawnAction,
    SubagentWriteAction, ToolPolicy, UnavailableAnswerer, Verdict, VerdictKind,
};
pub use ask::{
    AskTool, QuestionAnswer, QuestionAsker, QuestionError, QuestionItem, QuestionOption,
    QuestionPrompt, UnavailableAsker,
};
#[cfg(not(feature = "sandbox"))]
pub(crate) use bash::HostBashExecutor;
#[cfg(feature = "sandbox")]
pub(crate) use bash::OutputCapture;
pub(crate) use bash::{
    BashExecutor, BashRequest, CommandEnvironment, CommandStart, OwnedBashRequest, RawExit, RawRun,
    TaskControl,
};
pub use bash::{BashTool, PlatformShellError, verify_platform_shell};
pub(crate) use bash::{
    DEFAULT_TIMEOUT_SECONDS, RunCommandSpec, RunProgramSpec, run_command, run_program,
};
pub use edit::{ApplyEffortKey, ApplyModelKey, EditMode, EditModeKey};
pub(crate) use edit::{EditTool, hashline::EditSnapshots};
pub(crate) use files::{FileAccess, FullReads, HostFileAccess, PathWriteLocks};
pub(crate) use host_processes::{ProcessTree, stop_leftover_processes};
pub(crate) use memory::MemoryTool;
pub(crate) use plan::PlanTool;
pub(crate) use read::ReadTool;
pub(crate) use results::{ByteCount, OutputFile, OutputFileId, OutputRecorder, OutputSpool};
pub use results::{
    ChildReport, EffectOutcome, ExecutionOutcome, OutputFileError, OutputFileReference, TaskReport,
    Termination, ToolResult,
};
pub(crate) use results::{
    DEFAULT_OUTPUT_LIMITS, OutputFiles, SaveSpoolSpec, bound_head, save_spool_with_cap,
    tool_call_payload, tool_result_payload,
};
pub(crate) use skill::SkillTool;
pub use tool::{Tool, ToolCallContext, ToolRegistry, ToolRole};
pub(crate) use tool::{interrupted_tool_result, lost_tool_result};
pub(crate) use write::WriteTool;
