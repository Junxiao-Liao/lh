use crate::{agents::child_notice, session_events::SessionNotice, tools::tasks::task_notice};

const LINES_OF_AN_OBJECTIVE: usize = 3;

pub fn session_notice(text: &str) -> Option<SessionNotice> {
    task_notice(text)
        .or_else(|| child_notice(text))
        .or_else(|| goal_notice(text))
}

fn goal_notice(text: &str) -> Option<SessionNotice> {
    let (header, body) = text.split_once("]\n")?;
    let title = header
        .strip_prefix('[')
        .filter(|title| title.starts_with("goal ") && !title.contains('\n'))?;
    let shown_lines = if title.starts_with("goal turn ") {
        0
    } else {
        LINES_OF_AN_OBJECTIVE
    };
    Some(SessionNotice {
        title: title.to_owned(),
        excerpt: body
            .lines()
            .take_while(|line| !line.trim().is_empty())
            .take(shown_lines)
            .collect::<Vec<_>>()
            .join("\n"),
        body: body.to_owned(),
    })
}
