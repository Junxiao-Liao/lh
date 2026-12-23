use std::{
    collections::HashMap,
    sync::{Arc, atomic::AtomicBool},
};

use rust_i18n::t;
use tokio_util::sync::CancellationToken;

use crate::{
    entry_tree::EntryOrdinal,
    provider::{ToolCall, ToolDefinition},
    session_events::ToolProgress,
    store::TimestampMs,
    tools::ExecutionLocation,
};

use super::{
    approval::Approver,
    results::{EffectOutcome, ExecutionOutcome, OutputRecorder, Termination, ToolResult},
    strings::{LOST_RESULT, UNKNOWN_TOOL},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ToolRole {
    #[default]
    General,
    WebSearch,
    WebFetch,
}

impl ToolRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::WebSearch => "web_search",
            Self::WebFetch => "web_fetch",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "general" => Some(Self::General),
            "web_search" | "web-search" => Some(Self::WebSearch),
            "web_fetch" | "web-fetch" => Some(Self::WebFetch),
            _ => None,
        }
    }
}

#[async_trait::async_trait]
pub trait Tool: Send + Sync {
    fn name(&self) -> &str;

    fn description(&self) -> &str;

    fn input_schema(&self) -> serde_json::Value;

    fn role(&self) -> ToolRole {
        ToolRole::General
    }

    fn role_priority(&self) -> i32 {
        0
    }

    fn execution_location(&self) -> ExecutionLocation {
        ExecutionLocation::Host
    }

    async fn execute(&self, call: &ToolCall, context: &ToolCallContext<'_>) -> ToolResult;
}

pub struct ToolCallContext<'a> {
    pub call_entry: EntryOrdinal,
    pub now: TimestampMs,
    pub interrupt: Arc<AtomicBool>,
    pub cancel: CancellationToken,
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

    pub fn tools_with_role(&self, role: ToolRole) -> Vec<String> {
        let mut entries: Vec<(i32, &str)> = self
            .tools
            .values()
            .filter(|tool| tool.role() == role)
            .map(|tool| (tool.role_priority(), tool.name()))
            .collect();
        entries.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(right.1)));
        entries
            .into_iter()
            .map(|(_, name)| name.to_owned())
            .collect()
    }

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

    pub fn execution_location(&self, tool_name: &str) -> ExecutionLocation {
        self.tools
            .get(tool_name)
            .map(|tool| tool.execution_location())
            .unwrap_or(ExecutionLocation::Host)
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

pub fn interrupted_tool_result(call: &ToolCall, location: ExecutionLocation) -> ToolResult {
    ToolResult {
        execution_location: location,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Rejected,
        effect_outcome: EffectOutcome::None,
        termination: Some(Termination::Interrupted),
        exit_code: None,
        bounded_output: None,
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
