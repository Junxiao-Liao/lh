use crate::{
    agents::{ChildEndUpdate, ChildRunResult, ChildSpawnRequest},
    project_state::{project_state_paths, session_output_recorded_path},
    session_debug_log::DebugEventKind,
    session_events::{ChildDisposition, ChildSummary, SessionEvent, TaskState},
    store::{SessionDatabase, SessionId, SpoolCap, TimestampMs, write_bounded_file},
    tools::{
        ByteCount, DEFAULT_OUTPUT_LIMITS, OutputFile, OutputFileId, OutputFileReference,
        OutputRecorder, bound_head,
    },
};
use rust_i18n::t;

use super::{
    child_runner::{self, ChildRunOutput},
    registry::Inner,
};

pub(super) async fn finish(
    inner: &Inner,
    request: &ChildSpawnRequest,
    child_id: &SessionId,
    output: ChildRunOutput,
    now: TimestampMs,
    generation: u64,
) -> ChildRunResult {
    let tracked = inner.live_snapshot(child_id, generation);
    let owns_live = tracked.is_some();
    let summary = build_summary(tracked, request, child_id, &output);
    let state = summary.state;
    let bounded = bound_head(&output.report, &DEFAULT_OUTPUT_LIMITS);
    let report = bounded.text.unwrap_or_default();
    let output_file = if bounded.omission.is_some() {
        match &output.database {
            Some(database) => spool_report(inner, child_id, database, &output.report, now)
                .await
                .ok(),
            None => None,
        }
    } else {
        None
    };
    if owns_live {
        let _ = inner
            .runs
            .set_end(
                child_id,
                ChildEndUpdate {
                    state,
                    disposition: summary.disposition,
                    ended_at: now,
                    failure_reason: summary.failure_reason.as_deref(),
                    resumable: summary.resumable,
                },
            )
            .await;
    }
    let readable_output_file = output_file
        .clone()
        .map(|file| file.resolved_in(&project_state_paths(&inner.assembly.workspace_root)));
    let notification = build_notification(
        request,
        &summary,
        &output,
        &report,
        readable_output_file.as_ref(),
    )
    .await;
    if owns_live {
        if !notification.is_empty() {
            inner.admit_notice(&notification, now).await;
        }
        inner
            .report_interruption_by_session_close(&summary, request.notify_parent, now)
            .await;
    }
    if owns_live {
        inner.events.emit(SessionEvent::ChildCompleted {
            child: summary.clone(),
            notification,
        });
    }
    inner.debug_log.record(
        now,
        DebugEventKind::ChildLifecycle {
            child_id: child_id.as_str().to_owned(),
            agent: summary.agent.clone(),
            disposition: summary.disposition.as_str().to_owned(),
            phase: state.as_str().to_owned(),
            model: (!summary.model.is_empty()).then(|| summary.model.clone()),
        },
    );
    let result = ChildRunResult {
        summary,
        status: state,
        report,
        full_report: output.report,
        usage: output.usage,
        output_file,
    };
    if let Some(live) = inner.take_live(child_id, generation) {
        let _ = live.completion.send(Some(result.clone()));
    }
    result
}

fn build_summary(
    tracked: Option<(ChildSummary, bool)>,
    request: &ChildSpawnRequest,
    child_id: &SessionId,
    output: &ChildRunOutput,
) -> ChildSummary {
    let (mut summary, terminating) = match tracked {
        Some((summary, terminating)) => (summary, terminating),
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
                model: request.model.as_str().to_owned(),
                attempt: 1,
                failure_reason: output.failure_reason.clone(),
                resumable: output.resumable,
            },
            false,
        ),
    };
    let state = if terminating {
        TaskState::Interrupted
    } else {
        output.state
    };
    let failure_reason = if state == TaskState::Completed {
        None
    } else {
        output.failure_reason.clone().or_else(|| {
            (state == TaskState::Interrupted)
                .then(|| t!(crate::session::strings::CHILD_CANCELLED).to_string())
        })
    };
    summary.state = state;
    summary.failure_reason = failure_reason;
    summary.resumable = output.resumable || request.resuming;
    summary
}

async fn build_notification(
    request: &ChildSpawnRequest,
    summary: &ChildSummary,
    output: &ChildRunOutput,
    report: &str,
    output_file: Option<&OutputFileReference>,
) -> String {
    if summary.disposition != ChildDisposition::Background || !request.notify_parent {
        return String::new();
    }
    match summary.state {
        TaskState::Failed => {
            let last_step = match &output.database {
                Some(database) => child_runner::inspect_database(database)
                    .await
                    .last_completed_step
                    .unwrap_or_else(|| "none".to_owned()),
                None => "none".to_owned(),
            };
            let reason = summary
                .failure_reason
                .as_deref()
                .filter(|text| !text.is_empty())
                .unwrap_or(report);
            t!(
                crate::session::strings::CHILD_FAILURE_NOTIFICATION,
                agent = summary.agent.as_str(),
                label = summary.label.as_str(),
                child_id = summary.child_id.as_str(),
                reason = reason,
                last_step = last_step.as_str()
            )
            .to_string()
        }
        TaskState::Interrupted => String::new(),
        state => child_notification(
            &summary.agent,
            &summary.label,
            summary.child_id.as_str(),
            state,
            report,
            output_file.map(|file| file.path.as_str()),
        ),
    }
}

async fn spool_report(
    inner: &Inner,
    child_id: &SessionId,
    database: &SessionDatabase,
    report: &str,
    now: TimestampMs,
) -> Result<OutputFileReference, String> {
    let directory = crate::project_state::session_output_directory(
        &inner.assembly.workspace_root,
        child_id.as_str(),
    );
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let file_name = format!("report-{}.txt", now.0);
    let written = write_bounded_file(
        &directory.join(&file_name),
        report.as_bytes(),
        SpoolCap::tool_report(),
    )
    .map_err(|error| error.to_string())?;
    let recorded = session_output_recorded_path(child_id.as_str(), &file_name);
    let id = OutputFileId::new(format!("{}-report-{}", child_id.as_str(), now.0))
        .map_err(|error| error.to_string())?;
    let file = OutputFile {
        id: id.clone(),
        path: recorded.clone(),
        byte_count: ByteCount(i64::try_from(written.bytes_written).unwrap_or(i64::MAX)),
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

pub(super) fn child_notification(
    agent: &str,
    label: &str,
    child_id: &str,
    state: TaskState,
    report: &str,
    output_path: Option<&str>,
) -> String {
    let mut text = t!(
        crate::session::strings::CHILD_NOTIFICATION,
        agent = agent,
        state = state.as_str(),
        label = label,
        child_id = child_id,
        report = report
    )
    .to_string();
    if let Some(path) = output_path {
        text.push_str(&t!(crate::session::strings::FULL_REPORT_LINE, path = path));
    }
    text
}
