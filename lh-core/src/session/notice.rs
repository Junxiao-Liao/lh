use crate::{agents::child_notice, session_events::SessionNotice, tools::tasks::task_notice};

pub fn session_notice(text: &str) -> Option<SessionNotice> {
    task_notice(text).or_else(|| child_notice(text))
}
