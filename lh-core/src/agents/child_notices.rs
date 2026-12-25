use crate::{
    prompts::{prompt_text, render_template},
    session_events::ChildSummary,
};

const RESUME_HINT: &str = include_str!("../../prompts/agents/child_resume_hint.md");
const CANCELLED_BY_USER: &str = include_str!("../../prompts/agents/child_cancelled_by_user.md");
const INTERRUPTED_BY_SESSION_CLOSE: &str =
    include_str!("../../prompts/agents/child_interrupted_by_session_close.md");

pub(crate) fn cancelled_by_user_notice(child: &ChildSummary) -> String {
    unfinished_child_notice(CANCELLED_BY_USER, child)
}

pub(crate) fn interrupted_by_session_close_notice(child: &ChildSummary) -> String {
    unfinished_child_notice(INTERRUPTED_BY_SESSION_CLOSE, child)
}

pub(crate) fn resume_hint(child_id: &str) -> String {
    render_template(prompt_text(RESUME_HINT), &[("child_id", child_id)])
}

fn unfinished_child_notice(template: &str, child: &ChildSummary) -> String {
    let notice = render_template(
        prompt_text(template),
        &[
            ("agent", child.agent.as_str()),
            ("label", child.label.as_str()),
            ("child_id", child.child_id.as_str()),
        ],
    );
    if child.resumable {
        format!("{notice}\n{}", resume_hint(child.child_id.as_str()))
    } else {
        notice
    }
}
