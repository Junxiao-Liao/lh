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
        operation: format!("{} entries", entries.len()),
        bounded_output: Some(
            t!(
                PLAN_UPDATED,
                total = entries.len(),
                completed = completed,
                in_progress = in_progress
            )
            .to_string(),
        ),
        ..ToolResult::new(call, ExecutionOutcome::Completed, EffectOutcome::Committed)
    }
}
