use rust_i18n::t;

use super::{
    strings::{
        EFFECT_COMMITTED, EFFECT_PARTIAL, EFFECT_POSSIBLE, STATUS_EXIT, STATUS_FAILED,
        STATUS_INTERRUPTED, STATUS_REJECTED, STATUS_RUNNING, STATUS_SIGNALED, STATUS_TIMED_OUT,
        STATUS_UNKNOWN,
    },
    tool_result::{EffectOutcome, ExecutionOutcome, ToolResult},
};
use crate::store::Termination;

pub fn status_clauses(result: &ToolResult) -> Vec<String> {
    let mut clauses = Vec::new();
    if let Some(clause) = outcome_clause(result) {
        clauses.push(clause);
    }
    if let Some(clause) = effect_clause(result.effect_outcome) {
        clauses.push(clause);
    }
    clauses
}

fn outcome_clause(result: &ToolResult) -> Option<String> {
    if let Some(exit_code) = result.exit_code {
        return Some(t!(STATUS_EXIT, exit_code = exit_code).to_string());
    }
    match result.termination {
        Some(Termination::TimedOut { seconds }) => {
            return Some(t!(STATUS_TIMED_OUT, seconds = seconds).to_string());
        }
        Some(Termination::Interrupted) => return Some(t!(STATUS_INTERRUPTED).to_string()),
        Some(Termination::Signaled { signal }) => {
            return Some(t!(STATUS_SIGNALED, signal = signal).to_string());
        }
        None => {}
    }
    let key = match result.execution_outcome {
        ExecutionOutcome::Completed => return None,
        ExecutionOutcome::Running => STATUS_RUNNING,
        ExecutionOutcome::Rejected => STATUS_REJECTED,
        ExecutionOutcome::Failed => STATUS_FAILED,
        ExecutionOutcome::Unknown => STATUS_UNKNOWN,
    };
    Some(t!(key).to_string())
}

fn effect_clause(outcome: EffectOutcome) -> Option<String> {
    let key = match outcome {
        EffectOutcome::None | EffectOutcome::Unknown => return None,
        EffectOutcome::Committed => EFFECT_COMMITTED,
        EffectOutcome::Partial => EFFECT_PARTIAL,
        EffectOutcome::Possible => EFFECT_POSSIBLE,
    };
    Some(t!(key).to_string())
}
