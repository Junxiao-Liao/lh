use crate::{
    prompts::{on_one_line, prompt_text, render_template},
    session_events::{ChildSummary, SessionNotice, TaskState},
};

const EXCERPT_LINES: usize = 3;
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

pub(crate) fn child_notice(text: &str) -> Option<SessionNotice> {
    let (header, body) = text
        .split_once(")]\n")
        .or_else(|| Some((text.strip_suffix(")]")?, "")))?;
    let (title, _child_id) = header.strip_prefix("[subagent ")?.rsplit_once(" (child ")?;
    let (_agent, state) = title.split_once(' ')?;
    let excerpt_lines = if state.starts_with(TaskState::Completed.as_str()) {
        EXCERPT_LINES
    } else {
        usize::from(state.starts_with(TaskState::Failed.as_str()))
    };
    let excerpt = body
        .lines()
        .filter(|line| !line.trim().is_empty())
        .take(excerpt_lines)
        .collect::<Vec<_>>()
        .join("\n");
    Some(SessionNotice {
        title: on_one_line(title),
        excerpt,
        body: body.to_owned(),
    })
}
