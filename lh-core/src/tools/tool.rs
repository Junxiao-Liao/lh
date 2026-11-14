use std::{collections::HashMap, sync::Arc, sync::atomic::AtomicBool};

use rust_i18n::t;

use crate::{entry_tree::EntryOrdinal, provider::ToolCall, store::TimestampMs};

use super::{
    approval::Approver,
    results::{EffectOutcome, ExecutionOutcome, OutputRecorder, ToolResult},
    strings::{LOST_RESULT, UNKNOWN_TOOL},
};

#[async_trait::async_trait]
pub trait Tool: Send + Sync {
    fn name(&self) -> &str;

    fn description(&self) -> &str;

    fn input_schema(&self) -> serde_json::Value;

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult;
}

pub struct ToolCallContext<'a> {
    pub call_entry: EntryOrdinal,
    pub now: TimestampMs,
    pub interrupt: Arc<AtomicBool>,
    pub approval: Approver<'a>,
    pub output: &'a OutputRecorder,
}

pub struct ToolRegistry {
    tools: HashMap<String, Arc<dyn Tool>>,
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

    pub fn register(&mut self, tool: Arc<dyn Tool>) {
        self.tools.insert(tool.name().to_owned(), tool);
    }

    pub async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult {
        match self.tools.get(call.tool_name.as_str()) {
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
