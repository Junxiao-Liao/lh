use std::sync::Weak;

use crate::session_events::SessionEvent;

use super::{registry::TaskRegistry, stall};

pub(super) async fn run(weak: Weak<TaskRegistry>) {
    loop {
        let Some(registry) = weak.upgrade() else {
            break;
        };
        let threshold = registry.stall_threshold();
        tokio::time::sleep(stall::watchdog_interval(threshold)).await;
        let Some(registry) = weak.upgrade() else {
            break;
        };
        if registry.is_shutting_down() || !registry.has_running_background() {
            registry.watchdog_finished();
            break;
        }
        for (task, text) in registry.stall_notices(threshold) {
            let now = super::registry::current_timestamp();
            let _ = registry.mark_stall_notified(&task.task_id).await;
            let _ = registry.admit_notification(&text, now).await;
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
