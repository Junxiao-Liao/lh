use lh_core::api::session::{ChildSummary, TaskState};

pub(crate) fn can_resume(child: &ChildSummary) -> bool {
    child.resumable && matches!(child.state, TaskState::Interrupted | TaskState::Failed)
}

pub(crate) fn can_cancel(child: &ChildSummary) -> bool {
    child.state.is_active()
}
