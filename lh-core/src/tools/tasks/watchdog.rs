//! The stall watchdog loop: it lives only while a non-monitor background task
//! runs, so an idle session keeps no worker. Each tick it asks the registry
//! which tasks earn a stall notice, admits those notices and emits the live
//! events, then exits when no running background task remains.

use std::sync::Weak;

use crate::{session_debug_log::DebugEventKind, session_events::SessionEvent};

use super::{registry::TaskRegistry, stall};

pub async fn run(weak: Weak<TaskRegistry>) {
    loop {
        let Some(registry) = weak.upgrade() else { break };
        let threshold = registry.stall_threshold();
        tokio::time::sleep(stall::watchdog_interval(threshold)).await;
        let Some(registry) = weak.upgrade() else { break };
        if registry.is_shutting_down() || !registry.has_running_background() {
            registry.watchdog_finished();
            break;
        }
        for (task, text) in registry.stall_notices(threshold) {
            let now = super::registry::current_timestamp();
            let _ = registry.mark_stall_notified(&task.task_id).await;
            let _ = registry.admit_notification(&text, now).await;
            registry.debug_log().record(
                now,
                DebugEventKind::TaskLifecycle {
                    task_id: task.task_id.as_str().to_owned(),
                    disposition: task.disposition.as_str().to_owned(),
                    phase: "stalled".to_owned(),
                    exit_code: None,
                    location: None,
                },
            );
            registry.events().emit(SessionEvent::BackgroundTaskStalled {
                task,
                notification: text,
            });
        }
        if !registry.has_running_background() {
            registry.watchdog_finished();
            break;
        }
    }
}