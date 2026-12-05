use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use lh_core::{
    EntryKind, EntryPayload, ExecutionOutcome, MessageEntry, TurnLoopError, decode_entry,
    render_subtask_report,
};

use crate::engine::now_ms;

use super::{
    args::{ExecOptions, ExecOutputMode, exit_code},
    error::ExecFailure,
    events::current_execution_location,
    output::{
        BoundedChildOutput, BoundedTaskOutput, ExecErrorKind, ExecJsonResult, ExecJsonlEvent,
        ExecStatus, TypedExecError, redact_text, strip_ansi,
    },
    preflight::{PreparedExec, prepare},
};

pub async fn run(options: ExecOptions) -> i32 {
    let PreparedExec {
        prompt,
        session_id,
        model,
        secrets,
        answerer,
        asker,
        events,
        runtime,
        runner,
    } = match prepare(&options).await {
        Ok(prepared) => prepared,
        Err(failure) => return failure.emit(&options),
    };

    events.emit_jsonl(&ExecJsonlEvent::Start {
        session_id: session_id.as_str().to_owned(),
        model: Some(model.clone()),
        allow_mutations: options.allow_mutations,
        execution_location: current_execution_location(),
    });

    if let Err(error) = runner.submit(&prompt, now_ms()).await {
        runner.terminate_background(now_ms()).await;
        runner.end_session().await;
        runtime.close_extensions().await;
        return ExecFailure::failed(error.to_string())
            .with_session(session_id.as_str())
            .with_model(&model)
            .with_secrets((*secrets).clone())
            .emit(&options);
    }

    let interrupt = runner.interrupt();
    let sig_done = Arc::new(AtomicBool::new(false));
    let sig_flag = Arc::clone(&sig_done);
    let signal_task = tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            sig_flag.store(true, Ordering::Relaxed);
            interrupt.request();
        }
    });

    let turn_result = runner.run_turns(&mut now_ms).await;
    signal_task.abort();
    runner.terminate_background(now_ms()).await;
    runner.end_session().await;
    runtime.close_extensions().await;

    let effective_model = Some(runner.model());
    let usage = runner.usage_totals().await.ok().map(Into::into);
    let branch_entries = runner.active_branch_entries().await.unwrap_or_default();
    let final_text = extract_final_assistant_text(&branch_entries, &secrets);
    let any_tool_failed = has_failed_tool_after_last_user(&branch_entries);
    let children = collect_bounded_children(&branch_entries, &secrets);
    let tasks = runner
        .background_tasks()
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|task| BoundedTaskOutput {
            task_id: task.task_id.as_str().to_owned(),
            disposition: task.disposition.as_str(),
            state: task.state.as_str().to_owned(),
            label: redact_text(&strip_ansi(&task.label), &secrets),
            exit_code: task.exit_code,
        })
        .collect();

    let pending_approval = answerer.take_pending();
    let pending_question = asker.take_pending();

    let (status, reason, error, code) = match turn_result {
        Err(TurnLoopError::Interrupted) => interrupted_outcome(&secrets),
        _ if sig_done.load(Ordering::Relaxed) => interrupted_outcome(&secrets),
        Ok(_) if pending_question.is_some() => {
            let question_text = pending_question
                .as_ref()
                .map(|q| q.question.as_str())
                .unwrap_or("");
            let msg = format!("needs_input: {question_text}");
            (
                ExecStatus::NeedsInput,
                Some(msg.clone()),
                Some(TypedExecError {
                    kind: ExecErrorKind::NeedsInput,
                    message: msg,
                }),
                exit_code::NEEDS_ACTION,
            )
        }
        Ok(_) if pending_approval.is_some() => {
            let approval_desc = pending_approval
                .as_ref()
                .map(|a| format!("{}: {}", a.action_kind, a.resource))
                .unwrap_or_default();
            let msg = format!("approval_required: {approval_desc}");
            (
                ExecStatus::ApprovalRequired,
                Some(msg.clone()),
                Some(TypedExecError {
                    kind: ExecErrorKind::ApprovalRequired,
                    message: msg,
                }),
                exit_code::NEEDS_ACTION,
            )
        }
        Err(err) => {
            let clean = redact_text(&strip_ansi(&err.to_string()), &secrets);
            (
                ExecStatus::Failed,
                Some(clean.clone()),
                Some(TypedExecError {
                    kind: ExecErrorKind::Provider,
                    message: clean,
                }),
                exit_code::FAILURE,
            )
        }
        Ok(_) if any_tool_failed && final_text.is_empty() => {
            let msg = "tool execution failed".to_owned();
            (
                ExecStatus::Failed,
                Some(msg.clone()),
                Some(TypedExecError {
                    kind: ExecErrorKind::ToolFailure,
                    message: msg,
                }),
                exit_code::FAILURE,
            )
        }
        Ok(_) => (ExecStatus::Completed, None, None, exit_code::SUCCESS),
    };

    if let Some(ref typed_err) = error {
        events.emit_jsonl(&ExecJsonlEvent::Error {
            kind: typed_err.kind,
            message: typed_err.message.clone(),
        });
    }

    let result = ExecJsonResult {
        session_id: session_id.as_str().to_owned(),
        status,
        final_text: final_text.clone(),
        reason: reason.clone(),
        allow_mutations: options.allow_mutations,
        execution_location: current_execution_location(),
        model: effective_model,
        usage,
        children,
        tasks,
        pending_approval,
        pending_question,
        error,
    };

    match options.output {
        ExecOutputMode::Text => {
            if !final_text.is_empty() {
                println!("{final_text}");
            }
            if let Some(reason_text) = reason {
                events.emit_diagnostic(&reason_text);
            }
        }
        ExecOutputMode::Json => {
            if let Ok(encoded) = serde_json::to_string(&result) {
                println!("{}", redact_text(&strip_ansi(&encoded), &secrets));
            }
        }
        ExecOutputMode::Jsonl => {
            events.emit_jsonl(&ExecJsonlEvent::Result {
                result: Box::new(result),
            });
        }
    }

    code
}

fn interrupted_outcome(
    secrets: &[String],
) -> (ExecStatus, Option<String>, Option<TypedExecError>, i32) {
    let message = TurnLoopError::Interrupted.to_string();
    (
        ExecStatus::Interrupted,
        Some(message.clone()),
        Some(TypedExecError {
            kind: ExecErrorKind::Interruption,
            message: redact_text(&message, secrets),
        }),
        exit_code::INTERRUPTED,
    )
}

fn extract_final_assistant_text(entries: &[MessageEntry], secrets: &[String]) -> String {
    let tail = entries_after_last_user(entries);
    let text = tail
        .iter()
        .rev()
        .find_map(|entry| match decode_entry(entry) {
            EntryPayload::AssistantMessage(text) => Some(text),
            _ => None,
        })
        .unwrap_or_default();
    redact_text(&strip_ansi(&text), secrets)
}

fn has_failed_tool_after_last_user(entries: &[MessageEntry]) -> bool {
    entries_after_last_user(entries)
        .iter()
        .any(|entry| match decode_entry(entry) {
            EntryPayload::ToolResult(result) => {
                result.execution_outcome == ExecutionOutcome::Failed
            }
            _ => false,
        })
}

fn entries_after_last_user(entries: &[MessageEntry]) -> &[MessageEntry] {
    match entries
        .iter()
        .rposition(|entry| entry.kind == EntryKind::UserMessage)
    {
        Some(idx) => &entries[idx + 1..],
        None => entries,
    }
}

fn collect_bounded_children(
    entries: &[MessageEntry],
    secrets: &[String],
) -> Vec<BoundedChildOutput> {
    let mut children = Vec::new();
    for entry in entries {
        match decode_entry(entry) {
            EntryPayload::ToolResult(result) => {
                if let Some(child) = result.child {
                    children.push(BoundedChildOutput {
                        child_id: child.child_id.as_str().to_owned(),
                        agent: child.agent,
                        state: child.status.as_str().to_owned(),
                        model: None,
                        bounded_report: result
                            .bounded_output
                            .as_deref()
                            .map(|text| redact_text(&strip_ansi(text), secrets)),
                    });
                }
            }
            EntryPayload::SubtaskReport(report) => {
                children.push(BoundedChildOutput {
                    child_id: report.child_id.as_str().to_owned(),
                    agent: report.agent.clone(),
                    state: report.status.as_str().to_owned(),
                    model: None,
                    bounded_report: Some(redact_text(
                        &strip_ansi(&render_subtask_report(&report)),
                        secrets,
                    )),
                });
            }
            _ => {}
        }
    }
    children
}
