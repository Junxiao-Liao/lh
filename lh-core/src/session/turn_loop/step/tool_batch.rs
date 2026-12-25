use std::{sync::Arc, time::Duration};

use crate::{
    entry_tree::{EntryKind, EntryOrdinal},
    project_state::project_state_paths,
    provider::ToolCall,
    session::turn_loop::{engine::SessionEngine, error::TurnLoopError, hooks},
    session_debug_log::DebugEventKind,
    session_events::{SessionEvent, ToolOutcome, ToolProgress},
    store::TimestampMs,
    tools::{
        EffectOutcome, ExecutionLocation, ExecutionOutcome, Termination, ToolCallContext,
        ToolResult, interrupted_tool_result, tool_call_payload, tool_result_payload,
    },
};

use super::append_entry;

const TOOL_CANCEL_GRACE: Duration = Duration::from_millis(2500);

pub(super) async fn execute_tool_batch(
    engine: &SessionEngine,
    tool_calls: Vec<ToolCall>,
    mut leaf: EntryOrdinal,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<Option<EntryOrdinal>, TurnLoopError> {
    for call in tool_calls {
        if engine.interrupt_signal.is_requested() {
            return Ok(None);
        }
        let entry = append_entry(
            engine,
            EntryKind::ToolCall,
            &tool_call_payload(&call).map_err(|source| TurnLoopError::PayloadEncode { source })?,
            now(),
        )
        .await?;
        engine.events.emit(SessionEvent::ToolCallStarted {
            ordinal: entry.ordinal,
            call_id: call.call_id.clone(),
            tool_name: call.tool_name.clone(),
            operation: call.arguments.clone(),
        });
        let tool_start = now();
        engine.debug_log.record(
            tool_start,
            DebugEventKind::ToolDispatched {
                entry_ordinal: entry.ordinal.0,
                call_id: call.call_id.clone(),
                tool_name: call.tool_name.clone(),
            },
        );
        let mut result = dispatch_tool_call(engine, &call, entry.ordinal, now).await;
        for notice in engine.approval.drain_notices() {
            result.bounded_output = Some(match result.bounded_output.take() {
                Some(text) => format!("{notice}\n{text}"),
                None => notice,
            });
        }
        let result_entry = append_entry(
            engine,
            EntryKind::ToolResult,
            &tool_result_payload(&result)
                .map_err(|source| TurnLoopError::PayloadEncode { source })?,
            now(),
        )
        .await?;
        let result_ts = now();
        let waited_ms = engine.approval.take_user_wait(entry.ordinal).as_millis() as u64;
        let elapsed_ms = result_ts.0.saturating_sub(tool_start.0).max(0) as u64;
        let tool_duration_ms = elapsed_ms.saturating_sub(waited_ms);
        emit_tool_result(
            engine,
            &result,
            result_entry.ordinal,
            tool_duration_ms,
            result_ts,
        );
        leaf = result_entry.ordinal;
        if matches!(result.termination, Some(Termination::Interrupted)) {
            return Ok(None);
        }
    }
    Ok(Some(leaf))
}

async fn dispatch_tool_call(
    engine: &SessionEngine,
    call: &ToolCall,
    call_entry: EntryOrdinal,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> ToolResult {
    let cancel = engine.interrupt_signal.token();
    if cancel.is_cancelled() {
        return interrupted_tool_result(call, engine.tools.execution_location(&call.tool_name));
    }
    if !call.has_json_arguments() {
        return rejected_tool_result(call, rust_i18n::t!("tools.malformed_arguments").as_ref());
    }
    let before_denial = tokio::select! {
        biased;
        _ = cancel.cancelled() => None,
        denial = hooks::before_tool_call(engine, &call.tool_name, &call.arguments) => denial,
    };
    if cancel.is_cancelled() {
        return interrupted_tool_result(call, engine.tools.execution_location(&call.tool_name));
    }
    if let Some(reason) = before_denial {
        return rejected_tool_result(call, &reason);
    }
    let progress = ToolProgress::new(Arc::clone(&engine.events), call.call_id.clone());
    let context = ToolCallContext {
        call_entry,
        now: now(),
        interrupt: engine.interrupt_signal.flag(),
        cancel: cancel.clone(),
        approval: engine.approval.approver(),
        output: &engine.output_recorder,
        progress,
    };
    let mut exec_fut = Box::pin(engine.tools.execute(call, &context));
    let result = tokio::select! {
        biased;
        result = &mut exec_fut => result,
        _ = cancel.cancelled() => {
            match tokio::time::timeout(TOOL_CANCEL_GRACE, &mut exec_fut).await {
                Ok(result) => result,
                Err(_) => interrupted_tool_result(
                    call,
                    engine.tools.execution_location(&call.tool_name),
                ),
            }
        }
    };
    if !matches!(result.termination, Some(Termination::Interrupted)) {
        hooks::after_tool_result(engine, &call.tool_name, &result).await;
        if call.tool_name == "memory" {
            engine.context_cache.invalidate_memory();
        }
    }
    result
}

fn emit_tool_result(
    engine: &SessionEngine,
    result: &ToolResult,
    ordinal: EntryOrdinal,
    duration_ms: u64,
    result_ts: TimestampMs,
) {
    engine.events.emit(SessionEvent::ToolResultStored {
        ordinal,
        call_id: result.call_id.clone(),
        tool_name: result.tool_name.clone(),
        outcome: tool_outcome(result),
        bounded_output: result.bounded_output.clone(),
        output_file: result.output_file.as_ref().map(|file| {
            project_state_paths(&engine.workspace_root)
                .resolve_recorded_path(&file.path)
                .to_string_lossy()
                .into_owned()
        }),
        duration_ms,
    });
    engine.debug_log.record(
        result_ts,
        DebugEventKind::ToolCompleted {
            entry_ordinal: ordinal.0,
            call_id: result.call_id.clone(),
            tool_name: result.tool_name.clone(),
            location: match result.execution_location {
                ExecutionLocation::Host => "host".to_owned(),
                ExecutionLocation::Sandbox => "sandbox".to_owned(),
            },
            outcome: tool_outcome_name(result).to_owned(),
            effect_outcome: effect_outcome_name(result.effect_outcome).to_owned(),
            exit_code: result.exit_code,
            termination: result.termination.map(termination_name).map(str::to_owned),
            output_file_id: result
                .output_file
                .as_ref()
                .map(|file| file.output_file_id.as_str().to_owned()),
            duration_ms,
        },
    );
}

fn tool_outcome(result: &ToolResult) -> ToolOutcome {
    if matches!(result.termination, Some(Termination::Interrupted)) {
        return ToolOutcome::Interrupted;
    }
    match result.execution_outcome {
        ExecutionOutcome::Completed => ToolOutcome::Completed,
        ExecutionOutcome::Running => ToolOutcome::Running,
        ExecutionOutcome::Failed => ToolOutcome::Failed,
        ExecutionOutcome::Rejected => ToolOutcome::Rejected,
        ExecutionOutcome::Unknown => ToolOutcome::Unknown,
    }
}

fn tool_outcome_name(result: &ToolResult) -> &'static str {
    match tool_outcome(result) {
        ToolOutcome::Completed => "completed",
        ToolOutcome::Running => "running",
        ToolOutcome::Failed => "failed",
        ToolOutcome::Rejected => "rejected",
        ToolOutcome::Interrupted => "interrupted",
        ToolOutcome::Unknown => "unknown",
    }
}

fn effect_outcome_name(outcome: EffectOutcome) -> &'static str {
    match outcome {
        EffectOutcome::None => "none",
        EffectOutcome::Committed => "committed",
        EffectOutcome::Partial => "partial",
        EffectOutcome::Possible => "possible",
        EffectOutcome::Unknown => "unknown",
    }
}

fn termination_name(termination: Termination) -> &'static str {
    match termination {
        Termination::TimedOut { .. } => "timed_out",
        Termination::Interrupted => "interrupted",
        Termination::Signaled { .. } => "signaled",
    }
}

fn rejected_tool_result(call: &ToolCall, reason: &str) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Rejected,
        effect_outcome: EffectOutcome::None,
        termination: None,
        exit_code: None,
        bounded_output: Some(reason.to_owned()),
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
