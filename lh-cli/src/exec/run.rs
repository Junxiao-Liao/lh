use std::{
    io::{self, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use lh_core::api::agents::render_subtask_report;
use lh_core::api::cpu_profile::start_cpu_profile;
use lh_core::api::diagnostics::record_program_ready;
use lh_core::api::project_state::ProjectStatePaths;
use lh_core::api::session::{EntryKind, EntryPayload, MessageEntry, TurnLoopError, decode_entry};
use lh_core::api::tools::ExecutionOutcome;

use crate::{engine::now_ms, shutdown_signal::shutdown_requested};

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
    if let Some(duration) = options.cpu_profile
        && let Err(error) = start_cpu_profile(duration)
    {
        return ExecFailure::invalid(error.to_string()).emit(&options);
    }
    Box::pin(run_prompt(options)).await
}

async fn run_prompt(options: ExecOptions) -> i32 {
    let PreparedExec {
        prompt,
        session_id,
        model,
        secrets,
        answerer,
        events,
        runtime,
        runner,
    } = match Box::pin(prepare(&options)).await {
        Ok(prepared) => prepared,
        Err(failure) => return failure.emit(&options),
    };
    record_program_ready();

    events.emit_jsonl(&ExecJsonlEvent::Start {
        session_id: session_id.as_str().to_owned(),
        model: Some(model.clone()),
        allow_mutations: options.allow_mutations,
        execution_location: current_execution_location(),
    });

    if let Err(error) = runner.submit(prompt, now_ms()).await {
        runner.terminate_background(now_ms()).await;
        Box::pin(runner.end_session()).await;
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
        shutdown_requested().await;
        sig_flag.store(true, Ordering::Relaxed);
        interrupt.request();
    });

    let turn_result = Box::pin(runner.run_turns(&mut now_ms)).await;
    signal_task.abort();
    runner.terminate_background(now_ms()).await;
    Box::pin(runner.end_session()).await;
    runtime.close_extensions().await;

    let effective_model = Some(runner.model());
    let usage = runner.usage_totals().await.ok().map(Into::into);
    let (turn_result, branch_entries) = match (turn_result, runner.active_branch_entries().await) {
        (Ok(_), Err(error)) => (Err(error), Vec::new()),
        (turn_result, entries) => (turn_result, entries.unwrap_or_default()),
    };
    let final_text = extract_final_assistant_text(&branch_entries, &secrets);
    let any_tool_failed = has_failed_tool_after_last_user(&branch_entries);
    let children = collect_bounded_children(&branch_entries, &runner.project_state(), &secrets);
    let tasks = collect_bounded_tasks(&runner, &secrets).await;
    let pending_approval = answerer.take_pending();

    let (status, reason, error, code) = classify_outcome(
        turn_result,
        sig_done.load(Ordering::Relaxed),
        pending_approval.as_ref(),
        any_tool_failed,
        &final_text,
        &secrets,
    );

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
        error,
    };

    emit_final_output(&options, &events, &final_text, reason, result, &secrets);
    code
}

async fn collect_bounded_tasks(
    runner: &lh_core::api::session::SessionRunner,
    secrets: &[String],
) -> Vec<BoundedTaskOutput> {
    runner
        .background_tasks()
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|task| BoundedTaskOutput {
            task_id: task.task_id.as_str().to_owned(),
            disposition: task.disposition.as_str(),
            state: task.state.as_str().to_owned(),
            label: redact_text(&strip_ansi(&task.label), secrets),
            exit_code: task.exit_code,
        })
        .collect()
}

fn classify_outcome(
    turn_result: Result<Vec<lh_core::api::session::CompletedTurn>, TurnLoopError>,
    signaled: bool,
    pending_approval: Option<&super::output::PendingApproval>,
    any_tool_failed: bool,
    final_text: &str,
    secrets: &[String],
) -> (ExecStatus, Option<String>, Option<TypedExecError>, i32) {
    match turn_result {
        Err(TurnLoopError::Interrupted) => interrupted_outcome(secrets),
        _ if signaled => interrupted_outcome(secrets),
        Ok(_) if pending_approval.is_some() => {
            let approval_desc =
                pending_approval.map_or_default(|a| format!("{}: {}", a.action_kind, a.resource));
            let msg = rust_i18n::t!(
                crate::strings::EXEC_APPROVAL_REQUIRED,
                detail = approval_desc.as_str()
            )
            .to_string();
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
            let clean = redact_text(&strip_ansi(&err.to_string()), secrets);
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
            let msg = rust_i18n::t!(crate::strings::EXEC_TOOL_EXECUTION_FAILED).to_string();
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
    }
}

fn emit_final_output(
    options: &ExecOptions,
    events: &super::events::HeadlessEventSink,
    final_text: &str,
    reason: Option<String>,
    result: ExecJsonResult,
    secrets: &[String],
) {
    match options.output {
        ExecOutputMode::Text => {
            if !final_text.is_empty() {
                let _ = writeln!(io::stdout().lock(), "{final_text}");
            }
            if let Some(reason_text) = reason {
                events.emit_diagnostic(&reason_text);
            }
        }
        ExecOutputMode::Json => {
            if let Ok(encoded) = serde_json::to_string(&result) {
                let _ = writeln!(
                    io::stdout().lock(),
                    "{}",
                    redact_text(&strip_ansi(&encoded), secrets)
                );
            }
        }
        ExecOutputMode::Jsonl => {
            events.emit_jsonl(&ExecJsonlEvent::Result {
                result: Box::new(result),
            });
        }
    }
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
        Some(idx) => entries.get(idx + 1..).unwrap_or_default(),
        None => entries,
    }
}

fn collect_bounded_children(
    entries: &[MessageEntry],
    project: &ProjectStatePaths,
    secrets: &[String],
) -> Vec<BoundedChildOutput> {
    let mut children = Vec::new();
    for entry in entries {
        match decode_entry(entry).with_output_files_resolved_in(project) {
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
