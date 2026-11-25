use rust_i18n::t;

use crate::{
    provider::ToolCall,
    tools::{
        ExecutionLocation,
        results::{EffectOutcome, ExecutionOutcome, ToolResult},
    },
};

use super::super::strings::{ASK_CANCELLED, ASK_DECLINED, ASK_NEEDS_INPUT};

pub fn answered(call: &ToolCall, answer: String) -> ToolResult {
    build(call, ExecutionOutcome::Completed, answer)
}

pub fn needs_input(call: &ToolCall, question: &str) -> ToolResult {
    build(
        call,
        ExecutionOutcome::Rejected,
        t!(ASK_NEEDS_INPUT, question = question).to_string(),
    )
}

pub fn declined(call: &ToolCall) -> ToolResult {
    build(call, ExecutionOutcome::Rejected, t!(ASK_DECLINED).to_string())
}

pub fn cancelled(call: &ToolCall) -> ToolResult {
    build(call, ExecutionOutcome::Rejected, t!(ASK_CANCELLED).to_string())
}

pub fn rejected(call: &ToolCall, message: String) -> ToolResult {
    build(call, ExecutionOutcome::Rejected, message)
}

fn build(call: &ToolCall, execution_outcome: ExecutionOutcome, output: String) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: "ask".to_owned(),
        execution_outcome,
        effect_outcome: EffectOutcome::None,
        termination: None,
        exit_code: None,
        bounded_output: Some(output),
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
