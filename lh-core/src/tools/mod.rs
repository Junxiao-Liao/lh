pub mod approval;
pub mod bash;
pub mod results;

mod strings;

pub use approval::{
    Action, AllowBasis, Answer, AnswerError, Answerer, ApprovalDecision, ApprovalDecisions,
    ApprovalError, ApprovalGate, ApprovalPrompt, CommandAction, Decision, EgressAction,
    ExecutionLocation, FailClosedReviewer, GrantColumns, GrantId, GrantKey, GrantKind, GrantRecord,
    GrantRow, GrantScope, NewApprovalDecision, PathReadAction, ProjectGrantError,
    ProjectGrantStore, ReviewError, ReviewRequest, Reviewer, SessionGrants, StoredGrantScope,
    UnavailableAnswerer, Verdict, VerdictKind,
};
pub use bash::{BashTool, DEFAULT_TIMEOUT_SECONDS};
pub use results::{
    BoundedOutput, ByteCount, DEFAULT_OUTPUT_LIMITS, EffectOutcome, ExecutionOutcome, Omission,
    OutputFile, OutputFileError, OutputFileId, OutputFileReference, OutputFiles, OutputLimits,
    OutputRecorder, OutputSpool, OutputTail, ReachedLimit, Termination, ToolResult, bound_output,
    payload_tool_call, payload_tool_result, render_tool_result, tool_call_payload,
    tool_result_payload,
};

use std::{collections::HashMap, sync::Arc, sync::atomic::AtomicBool};

use rust_i18n::t;

use crate::{provider::ToolCall, session::entry_tree::EntryOrdinal, store::TimestampMs};

use self::strings::{LOST_RESULT, UNKNOWN_TOOL};

#[async_trait::async_trait]
pub trait Tool: Send {
    fn name(&self) -> &str;

    async fn execute(&mut self, call: &ToolCall, context: &mut ToolCallContext<'_>) -> ToolResult;
}

pub struct ToolCallContext<'a> {
    pub call_entry: EntryOrdinal,
    pub now: TimestampMs,
    pub interrupt: Arc<AtomicBool>,
    pub approval: &'a mut ApprovalGate,
    pub output: &'a mut OutputRecorder,
}

pub struct ToolRegistry {
    tools: HashMap<String, Box<dyn Tool>>,
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self {
            tools: HashMap::new(),
        }
    }

    pub fn register(&mut self, tool: Box<dyn Tool>) {
        self.tools.insert(tool.name().to_owned(), tool);
    }

    pub async fn execute(
        &mut self,
        call: &ToolCall,
        context: &mut ToolCallContext<'_>,
    ) -> ToolResult {
        match self.tools.get_mut(call.tool_name.as_str()) {
            Some(tool) => tool.execute(call, context).await,
            None => unknown_tool_result(call),
        }
    }
}

fn unknown_tool_result(call: &ToolCall) -> ToolResult {
    ToolResult {
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Rejected,
        effect_outcome: EffectOutcome::None,
        termination: None,
        exit_code: None,
        bounded_output: Some(t!(UNKNOWN_TOOL, tool_name = call.tool_name.as_str()).to_string()),
        omission: None,
        output_file: None,
        output_unavailable: false,
    }
}

pub fn lost_tool_result(call: &ToolCall) -> ToolResult {
    ToolResult {
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Unknown,
        effect_outcome: EffectOutcome::Possible,
        termination: None,
        exit_code: None,
        bounded_output: Some(t!(LOST_RESULT).to_string()),
        omission: None,
        output_file: None,
        output_unavailable: false,
    }
}
