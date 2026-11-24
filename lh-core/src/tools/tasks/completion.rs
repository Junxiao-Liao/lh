//! The completion path for a background task: once its process ends, finish
//! the spool into the output-file record, set the durable state, emit the live
//! event and admit the notification message. An interrupted task records its
//! state but admits nothing, so an interrupt never starts a turn by itself.

use std::sync::Arc;

use tokio::sync::oneshot;

use crate::{
    session_debug_log::DebugEventKind,
    session_events::{SessionEvent, TaskDisposition, TaskId, TaskState},
    tools::{ExecutionLocation, RawExit, RawRun, results::{DEFAULT_OUTPUT_LIMITS, OutputTail}},
};

use super::{
    notification,
    registry::{TaskRegistry, current_timestamp},
};

pub async fn watch(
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

    if let Some(spool) = run.spool.take()
        && let Some(id) = &output_file_id
    {
        let _ = registry
            .update_output_bytes(id, spool.byte_count() as i64)
            .await;
    }

    let (state, exit_code) = end_state(&run.exit, terminating);
    let _ = registry
        .store_handle()
        .set_state(&task_id, state, exit_code, None, Some(now))
        .await;

    let text = notification::completion_notification(
        task_id.as_str(),
        &label,
        disposition,
        &run.exit,
        run.tail.window(),
        output_path.as_deref(),
    );
    let summary = crate::session_events::TaskSummary {
        task_id: task_id.clone(),
        label,
        disposition,
        state,
        exit_code,
    };
    registry.events().emit(SessionEvent::BackgroundTaskCompleted {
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
    if !terminating && state != TaskState::Interrupted {
        let _ = registry.admit_notification(&text, now).await;
    }
    registry.admit_next_queued().await;
}

/// Map a run's end to the durable task state. A termination intent (interrupt
/// or session end) overrides the observed end to interrupted.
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn a_clean_exit_completes_and_a_nonzero_exit_fails() {
        assert_eq!(end_state(&RawExit::Exited { code: 0 }, false), (TaskState::Completed, Some(0)));
        assert_eq!(end_state(&RawExit::Exited { code: 2 }, false), (TaskState::Failed, Some(2)));
    }

    #[test]
    fn a_timeout_fails_and_a_signal_or_vm_death_is_unknown() {
        assert_eq!(end_state(&RawExit::TimedOut { seconds: 5 }, false).0, TaskState::Failed);
        assert_eq!(end_state(&RawExit::Signaled { signal: 9 }, false).0, TaskState::Unknown);
        assert_eq!(end_state(&RawExit::Unobserved, false).0, TaskState::Unknown);
    }

    #[test]
    fn a_termination_intent_overrides_the_observed_end() {
        assert_eq!(end_state(&RawExit::Exited { code: 0 }, true), (TaskState::Interrupted, None));
        assert_eq!(end_state(&RawExit::Unobserved, true), (TaskState::Interrupted, None));
        assert_eq!(end_state(&RawExit::Interrupted { started: true }, false).0, TaskState::Interrupted);
    }
}