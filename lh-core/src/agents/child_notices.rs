use crate::{
    prompts::{prompt_text, render_template},
    session_events::ChildSummary,
};

const RESUME_HINT: &str = include_str!("../../prompts/agents/child_resume_hint.md");
const CANCELLED_BY_USER: &str = include_str!("../../prompts/agents/child_cancelled_by_user.md");

pub(crate) fn cancelled_by_user_notice(child: &ChildSummary) -> String {
    let notice = render_template(
        prompt_text(CANCELLED_BY_USER),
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

pub(crate) fn resume_hint(child_id: &str) -> String {
    render_template(prompt_text(RESUME_HINT), &[("child_id", child_id)])
}
