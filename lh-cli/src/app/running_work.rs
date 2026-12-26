use lh_core::api::session::TaskState;

use rust_i18n::t;

use super::state::{AppState, Overlay, ToastKind};
use crate::ui::StatusBannerTone;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RunningWork {
    Turn,
    Tasks,
}

impl AppState {
    pub fn may_leave_running_work(&mut self, command: &str) -> bool {
        let question = match self.running_work() {
            None => return true,
            Some(RunningWork::Turn) => t!("app.enter_again_stops_turn"),
            Some(RunningWork::Tasks) => t!(
                "app.enter_again_stops_tasks",
                count = self.running_task_count()
            ),
        };
        if self.leaving_asked_for.take().as_deref() == Some(command) {
            self.toast = None;
            return true;
        }
        self.leaving_asked_for = Some(command.to_owned());
        match self.active_overlay_mut() {
            Some(Overlay::SessionPicker(picker)) => {
                picker.notice = Some((question.into_owned(), StatusBannerTone::Warning));
            }
            _ => {
                if let Some(session) = self.active_session_mut() {
                    session.keep_command_in_field(command);
                }
                self.set_toast(question, ToastKind::Warning);
            }
        }
        false
    }

    pub fn take_back_leaving_question(&mut self) {
        if self.leaving_asked_for.take().is_none() {
            return;
        }
        match self.active_overlay_mut() {
            Some(Overlay::SessionPicker(picker)) => picker.notice = None,
            _ => self.toast = None,
        }
    }

    pub fn running_work(&self) -> Option<RunningWork> {
        let session = self.sessions.get(self.root_session_id())?;
        if session.is_working() {
            return Some(RunningWork::Turn);
        }
        (self.running_task_count() > 0).then_some(RunningWork::Tasks)
    }

    pub fn running_task_count(&self) -> usize {
        let Some(session) = self.sessions.get(self.root_session_id()) else {
            return 0;
        };
        let tasks = session.tasks.iter().map(|task| task.state);
        let children = session.children.iter().map(|child| child.state);
        tasks
            .chain(children)
            .filter(|state| *state == TaskState::Running)
            .count()
    }
}
