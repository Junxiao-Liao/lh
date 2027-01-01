use std::{sync::Arc, time::Duration};

use crate::{
    compaction::MASK_MIN_CHARS,
    diagnostics::{Operation, record_named_operation},
    entry_tree::{EntryKind, EntryOrdinal},
    project_state::project_state_paths,
    provider::ToolCall,
    session::turn_loop::{engine::SessionEngine, error::TurnLoopError, hooks},
    session_events::{SessionEvent, ToolProgress},
    store::TimestampMs,
    tools::{
        ExecutionOutcome, ExternalOutput, Termination, ToolCallContext, ToolResult,
        interrupted_tool_result, results::tool_images, tool_call_payload, tool_result_payload,
    },
};

use super::append_entry;

const TOOL_CANCEL_GRACE: Duration = Duration::from_millis(2500);

pub(super) async fn execute_tool_batch(
    engine: &SessionEngine,
    tool_calls: Vec<ToolCall>,
    malformed_call: &str,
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
            role: engine.tools.role(&call.tool_name),
            operation: call.arguments.clone(),
        });
        let tool_start = now();
        let result = if call.has_json_arguments() {
            dispatch_tool_call(engine, &call, entry.ordinal, now).await
        } else {
            ToolResult::rejected(&call, malformed_call.to_owned())
        };
        let mut result =
            Box::pin(with_long_output_saved(engine, result, entry.ordinal, now())).await;
        for notice in engine.approval.drain_notices() {
            result.bounded_output = Some(match result.bounded_output.take() {
                Some(text) => format!("{notice}\n{text}"),
                None => notice,
            });
        }
        let waited_ms = engine.approval.take_user_wait(entry.ordinal).as_millis() as u64;
        let elapsed_ms = now().0.saturating_sub(tool_start.0).max(0) as u64;
        let duration_ms = elapsed_ms.saturating_sub(waited_ms);
        result.duration_ms = Some(duration_ms);
        let result_entry = append_entry(
            engine,
            EntryKind::ToolResult,
            &tool_result_payload(&result)
                .map_err(|source| TurnLoopError::PayloadEncode { source })?,
            now(),
        )
        .await?;
        emit_tool_result(engine, &result, result_entry.ordinal, duration_ms).await;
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
    let before_denial = tokio::select! {
        biased;
        _ = cancel.cancelled() => None,
        denial = hooks::before_tool_call(engine, &call.tool_name, &call.arguments) => denial,
    };
    if cancel.is_cancelled() {
        return interrupted_tool_result(call, engine.tools.execution_location(&call.tool_name));
    }
    if let Some(reason) = before_denial {
        return ToolResult::rejected(call, reason);
    }
    let progress = ToolProgress::new(
        Arc::clone(&engine.events),
        call.call_id.clone(),
        call.tool_name.clone(),
    );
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
    }
    result
}

async fn with_long_output_saved(
    engine: &SessionEngine,
    result: ToolResult,
    call_entry: EntryOrdinal,
    now: TimestampMs,
) -> ToolResult {
    let Some(text) = result
        .bounded_output
        .as_ref()
        .filter(|text| text.len() > MASK_MIN_CHARS)
        .filter(|_| result.output_file.is_none() && !result.output_unavailable)
        .filter(|_| result.served.is_none())
    else {
        return result;
    };
    let output = ExternalOutput {
        text: text.clone(),
        file_prefix: "tool",
        workspace_root: &engine.workspace_root,
        session_id: &engine.session_id,
    };
    ToolResult {
        output_file: output.save(call_entry, &engine.output_recorder, now).await,
        ..result
    }
}

async fn emit_tool_result(
    engine: &SessionEngine,
    result: &ToolResult,
    ordinal: EntryOrdinal,
    duration_ms: u64,
) {
    let project = project_state_paths(&engine.workspace_root);
    let images = tool_images(
        result,
        &engine.output_files,
        &project,
        &engine.workspace_root,
    )
    .await;
    engine.events.emit(SessionEvent::ToolResultStored {
        ordinal,
        call_id: result.call_id.clone(),
        tool_name: result.tool_name.clone(),
        outcome: result.outcome(),
        bounded_output: result.bounded_output.clone(),
        output_file: result.file_with_more_output().map(|file| {
            project
                .resolve_recorded_path(&file.path)
                .to_string_lossy()
                .into_owned()
        }),
        images,
        duration_ms,
    });
    record_named_operation(
        Operation::ToolCall,
        Some(&result.tool_name),
        Some(&engine.session_id),
        Duration::from_millis(duration_ms),
        result.execution_outcome == ExecutionOutcome::Failed,
    );
}
