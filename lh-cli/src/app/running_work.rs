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
        let states = session.tasks.iter().map(|task| task.state);
        states
            .chain(session.children.iter().map(|child| child.state))
            .any(|state| state == TaskState::Running)
            .then_some(RunningWork::Tasks)
    }
}
