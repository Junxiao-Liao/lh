//! The child completion path: bound the final report, spool an oversized one
//! into the child output directory, set the durable end state, emit the live
//! event and admit the parent notification for a natural background end. An
//! interrupted child records its state but admits nothing.

use crate::{
    agents::{ChildRunResult, ChildSpawnRequest},
    project_state::session_output_recorded_path,
    session_debug_log::DebugEventKind,
    session_events::{ChildDisposition, ChildSummary, SessionEvent, TaskState},
    store::{SessionDatabase, SessionId, TimestampMs},
    tools::{
        ByteCount, DEFAULT_OUTPUT_LIMITS, OutputFile, OutputFileId, OutputFileReference,
        OutputRecorder, bound_head,
    },
};

use super::{child_runner::ChildRunOutput, registry::Inner};

pub async fn finish(
    inner: &Inner,
    request: &ChildSpawnRequest,
    child_id: &SessionId,
    output: ChildRunOutput,
    now: TimestampMs,
) -> ChildRunResult {
    let live = inner.take_live(child_id);
    let completion_sender = live.as_ref().map(|live| live.completion.clone());
    let (mut summary, terminating) = match live {
        Some(live) => (live.summary, live.terminating),
        None => (
            ChildSummary {
                child_id: child_id.clone(),
                agent: request.agent.clone(),
                label: request.label.clone(),
                disposition: if request.background {
                    ChildDisposition::Background
                } else {
                    ChildDisposition::Foreground
                },
                state: output.state,
                model: request
                    .model
                    .as_ref()
                    .map(|model| model.as_str().to_owned())
                    .unwrap_or_else(|| {
                        crate::agents::resolve_backend(&inner.assembly.configuration.get())
                            .external_entry(&request.agent)
                            .map(|entry| entry.command.clone())
                            .unwrap_or_default()
                    }),
            },
            false,
        ),
    };
    let state = if terminating {
        TaskState::Interrupted
    } else {
        output.state
    };
    summary.state = state;

    let bounded = bound_head(&output.report, &DEFAULT_OUTPUT_LIMITS);
    let report = bounded.text.unwrap_or_default();
    let output_file = if bounded.omission.is_some() {
        match &output.database {
            Some(database) => {
                spool_report(inner, child_id, database, &output.report, now)
                    .await
                    .ok()
            }
            None => None,
        }
    } else {
        None
    };

    let _ = inner
        .runs
        .set_end(child_id, state, summary.disposition, now)
        .await;
    let notification = if summary.disposition == ChildDisposition::Background
        && state != TaskState::Interrupted
        && request.notify_parent
    {
        child_notification(
            &summary.agent,
            &summary.label,
            child_id.as_str(),
            state,
            &report,
            output_file.as_ref().map(|file| file.path.as_str()),
        )
    } else {
        String::new()
    };
    inner.events.emit(SessionEvent::ChildCompleted {
        child: summary.clone(),
        notification: notification.clone(),
    });
    inner.debug_log.record(
        now,
        DebugEventKind::ChildLifecycle {
            child_id: child_id.as_str().to_owned(),
            agent: summary.agent.clone(),
            disposition: summary.disposition.as_str().to_owned(),
            phase: state.as_str().to_owned(),
            model: (!summary.model.is_empty()).then(|| summary.model.clone()),
            external: matches!(
                crate::agents::resolve_backend(&inner.assembly.configuration.get()),
                crate::agents::DelegationBackend::External(_)
            ),
        },
    );
    if !notification.is_empty()
        && let Ok(payload) = serde_json::to_string(&notification)
    {
        let _ = inner.admission.admit(&payload, now).await;
    }
    inner.slots.release();
    let result = ChildRunResult {
        summary,
        status: state,
        report,
        usage: output.usage,
        output_file,
    };
    if let Some(sender) = completion_sender {
        let _ = sender.send(Some(result.clone()));
    }
    result
}

async fn spool_report(
    inner: &Inner,
    child_id: &SessionId,
    database: &SessionDatabase,
    report: &str,
    now: TimestampMs,
) -> Result<OutputFileReference, String> {
    let directory =
        crate::project_state::session_output_directory(&inner.assembly.workspace_root, child_id.as_str());
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let file_name = format!("report-{}.txt", now.0);
    std::fs::write(directory.join(&file_name), report).map_err(|error| error.to_string())?;
    let recorded = session_output_recorded_path(child_id.as_str(), &file_name);
    let id = OutputFileId::new(format!("{}-report-{}", child_id.as_str(), now.0))
        .map_err(|error| error.to_string())?;
    let file = OutputFile {
        id: id.clone(),
        path: recorded.clone(),
        byte_count: ByteCount(report.len() as i64),
        created_at: now,
    };
    OutputRecorder::new(database)
        .record(&file)
        .await
        .map_err(|error| error.to_string())?;
    Ok(OutputFileReference {
        output_file_id: id,
        path: recorded,
    })
}

/// The model-facing message a finished background child admits to the parent:
/// the run facts and the bounded report, never the child transcript.
pub fn child_notification(
    agent: &str,
    label: &str,
    child_id: &str,
    state: TaskState,
    report: &str,
    output_path: Option<&str>,
) -> String {
    let mut text = format!(
        "[subagent {agent} {}: {label} (child {child_id})]\n{report}",
        state.as_str()
    );
    if let Some(path) = output_path {
        text.push_str(&format!("\nFull report: {path}"));
    }
    text
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn a_notification_carries_the_run_facts_and_the_report() {
        let text = child_notification(
            "explore",
            "find the gate",
            "c-1",
            TaskState::Completed,
            "the gate lives in tools/approval",
            None,
        );
        assert!(text.starts_with("[subagent explore completed: find the gate (child c-1)]"));
        assert!(text.contains("the gate lives in tools/approval"));
        assert!(!text.contains("Full report:"));
    }

    #[test]
    fn a_spooled_notification_names_the_full_report() {
        let text = child_notification(
            "general",
            "implement",
            "c-2",
            TaskState::Completed,
            "head",
            Some(".agents/sessions/c-2/report-1.txt"),
        );
        assert!(text.ends_with("Full report: .agents/sessions/c-2/report-1.txt"));
    }
}