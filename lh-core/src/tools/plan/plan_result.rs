use crate::tools::ExecutionLocation;

use rust_i18n::t;

use crate::{
    provider::ToolCall,
    session_plan::{PlanEntry, PlanEntryStatus},
    tools::results::{EffectOutcome, ExecutionOutcome, ToolResult},
};

use super::super::strings::PLAN_UPDATED;

pub(super) fn updated(call: &ToolCall, entries: &[PlanEntry]) -> ToolResult {
    let completed = entries
        .iter()
        .filter(|entry| entry.status == PlanEntryStatus::Completed)
        .count();
    let in_progress = entries
        .iter()
        .filter(|entry| entry.status == PlanEntryStatus::InProgress)
        .count();
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: format!("{} entries", entries.len()),
        execution_outcome: ExecutionOutcome::Completed,
        effect_outcome: EffectOutcome::Committed,
        termination: None,
        exit_code: None,
        bounded_output: Some(
            t!(
                PLAN_UPDATED,
                total = entries.len(),
                completed = completed,
                in_progress = in_progress
            )
            .to_string(),
        ),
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

pub(super) fn rejected(call: &ToolCall, message: String) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Rejected,
        effect_outcome: EffectOutcome::None,
        termination: None,
        exit_code: None,
        bounded_output: Some(message),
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
