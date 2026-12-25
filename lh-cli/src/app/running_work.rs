use lh_core::api::session::TaskState;

use super::state::AppState;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RunningWork {
    Turn,
    Tasks,
}

impl AppState {
    pub fn running_work(&self) -> Option<RunningWork> {
        let session = self.sessions.get(self.root_session_id())?;
        if session.is_working() || session.active_slash_runs > 0 {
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
