use crate::tools::ExecutionLocation;

use std::{collections::HashMap, sync::Arc, sync::atomic::AtomicBool};

use rust_i18n::t;

use crate::{
    entry_tree::EntryOrdinal,
    provider::{ToolCall, ToolDefinition},
    session_events::ToolProgress,
    store::TimestampMs,
};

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

    /// Where this tool's actions run. Host-side tools keep the default; the
    /// executing tools report their executor's or file-access's location.
    fn execution_location(&self) -> ExecutionLocation {
        ExecutionLocation::Host
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult;
}

pub struct ToolCallContext<'a> {
    pub call_entry: EntryOrdinal,
    pub now: TimestampMs,
    pub interrupt: Arc<AtomicBool>,
    pub approval: Approver<'a>,
    pub output: &'a OutputRecorder,
    pub progress: ToolProgress,
}

#[derive(Clone)]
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

    /// The offered tool definitions in a stable name order, so the request
    /// prefix stays deterministic for cache accounting.
    pub fn definitions(&self) -> Vec<ToolDefinition> {
        let mut tools: Vec<&Arc<dyn Tool>> = self.tools.values().collect();
        tools.sort_by(|a, b| a.name().cmp(b.name()));
        tools
            .into_iter()
            .map(|tool| ToolDefinition {
                name: tool.name().to_owned(),
                description: tool.description().to_owned(),
                input_schema: tool.input_schema(),
            })
            .collect()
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
        execution_location: ExecutionLocation::Host,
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
        served: None,
        files: None,
        edit_mode: None,
        image: None,
        task: None,
        child: None,
    }
}

pub fn lost_tool_result(call: &ToolCall) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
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
        served: None,
        files: None,
        edit_mode: None,
        image: None,
        task: None,
        child: None,
    }
}
