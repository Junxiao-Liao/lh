use rust_i18n::t;

use crate::{
    provider::ToolCall,
    tools::results::{EffectOutcome, ExecutionOutcome, ToolResult},
};

use super::super::strings::{ASK_CANCELLED, ASK_DECLINED};

pub(super) fn answered(call: &ToolCall, answer: String) -> ToolResult {
    build(call, ExecutionOutcome::Completed, answer)
}

pub(super) fn declined(call: &ToolCall) -> ToolResult {
    build(
        call,
        ExecutionOutcome::Rejected,
        t!(ASK_DECLINED).to_string(),
    )
}

pub(super) fn cancelled(call: &ToolCall) -> ToolResult {
    build(
        call,
        ExecutionOutcome::Rejected,
        t!(ASK_CANCELLED).to_string(),
    )
}

pub(super) fn rejected(call: &ToolCall, message: String) -> ToolResult {
    build(call, ExecutionOutcome::Rejected, message)
}

fn build(call: &ToolCall, execution_outcome: ExecutionOutcome, output: String) -> ToolResult {
    ToolResult {
        operation: "ask".to_owned(),
        bounded_output: Some(output),
        ..ToolResult::new(call, execution_outcome, EffectOutcome::None)
    }
}
