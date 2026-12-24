use std::sync::Arc;

use tokio::sync::oneshot;

use crate::{
    session_debug_log::DebugEventKind,
    session_events::{SessionEvent, TaskDisposition, TaskId, TaskState},
    tools::{
        ExecutionLocation, RawExit, RawRun,
        results::{DEFAULT_OUTPUT_LIMITS, OutputTail},
    },
};

use super::{
    notification,
    registry::{TaskRegistry, current_timestamp},
};

pub(super) async fn watch(
    registry: Arc<TaskRegistry>,
    task_id: TaskId,
    completion: oneshot::Receiver<RawRun>,
) {
    let run = completion.await.unwrap_or_else(|_| RawRun {
        tail: OutputTail::new(DEFAULT_OUTPUT_LIMITS),
        exit: RawExit::Unobserved,
        spool: None,
        spool_failed: false,
    });
    finish(registry, task_id, run).await;
}

async fn finish(registry: Arc<TaskRegistry>, task_id: TaskId, mut run: RawRun) {
    let now = current_timestamp();
    let entry = registry.take_live(&task_id);
    let (label, disposition, output_path, output_file_id, terminating) = match &entry {
        Some(entry) => (
            entry
                .description
                .clone()
                .unwrap_or_else(|| entry.command.clone()),
            entry.disposition,
            entry.output_path.clone(),
            entry.output_file_id.clone(),
            entry.terminating,
        ),
        None => (
            task_id.as_str().to_owned(),
            TaskDisposition::Background,
            None,
            None,
            false,
        ),
    };
    let terminating = terminating || registry.is_shutting_down();

    if let Some(mut spool) = run.spool.take()
        && let Some(id) = &output_file_id
    {
        let _ = spool.finalize();
        let _ = registry
            .update_output_bytes(id, spool.byte_count() as i64)
            .await;
    }

    let (state, exit_code) = end_state(&run.exit, terminating);
    let _ = registry
        .store_handle()
        .set_state(&task_id, state, exit_code, None, Some(now))
        .await;

    let readable_output_path = output_path.map(|path| registry.readable_output_path(&path));
    let text = notification::completion_notification(
        task_id.as_str(),
        &label,
        disposition,
        &run.exit,
        run.tail.window(),
        readable_output_path.as_deref(),
    );
    let summary = crate::session_events::TaskSummary {
        task_id: task_id.clone(),
        label,
        disposition,
        state,
        exit_code,
    };
    if !terminating && state != TaskState::Interrupted {
        let _ = registry.admit_notification(&text, now).await;
    }
    registry
        .events()
        .emit(SessionEvent::BackgroundTaskCompleted {
            task: summary,
            notification: text.clone(),
        });
    let location = match registry.location() {
        ExecutionLocation::Host => "host",
        ExecutionLocation::Sandbox => "sandbox",
    };
    registry.debug_log().record(
        now,
        DebugEventKind::TaskLifecycle {
            task_id: task_id.as_str().to_owned(),
            disposition: disposition.as_str().to_owned(),
            phase: state.as_str().to_owned(),
            exit_code,
            location: Some(location.to_owned()),
        },
    );
    registry.debug_log().flush();
    registry.admit_next_queued().await;
}

fn end_state(exit: &RawExit, terminating: bool) -> (TaskState, Option<i32>) {
    if terminating {
        return (TaskState::Interrupted, None);
    }
    match exit {
        RawExit::Exited { code: 0 } => (TaskState::Completed, Some(0)),
        RawExit::Exited { code } => (TaskState::Failed, Some(*code)),
        RawExit::TimedOut { .. } => (TaskState::Failed, None),
        RawExit::Interrupted { .. } => (TaskState::Interrupted, None),
        RawExit::Signaled { .. } | RawExit::Unobserved => (TaskState::Unknown, None),
        RawExit::SpawnFailed { .. } => (TaskState::Failed, None),
        RawExit::Denied { .. } => (TaskState::Interrupted, None),
    }
}
