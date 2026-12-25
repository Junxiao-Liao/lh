use lh_core::api::session::{ChildSummary, TaskSummary};
use ratatui::{
    style::Style,
    text::{Line, Span},
};
use rust_i18n::t;

use super::footer::FooterRenderSpec;
use crate::{
    tasks::{
        child_actions::{can_cancel, can_resume},
        strings::{HINT_CANCEL, HINT_EXPAND, HINT_INSPECT, HINT_RESUME, HINT_RETURN},
    },
    terminal::Key,
    theme::Theme,
    ui::{KeyHint, glyphs::EMPTY_GUTTER, render_action_bar_with_hits, wrap_line},
};

pub struct FooterActionHit {
    pub start: u16,
    pub end: u16,
    pub key: Key,
}

struct FooterAction {
    key: Key,
    key_name: &'static str,
    label: String,
}

pub(super) fn append_focused_footer(
    visible: &mut Vec<Line<'static>>,
    spec: &FooterRenderSpec<'_>,
    show_detail: bool,
    theme: &Theme,
) -> Vec<FooterActionHit> {
    let selected_task = spec.tasks.get(spec.footer.selection);
    let selected_child = spec
        .footer
        .selection
        .checked_sub(spec.tasks.len())
        .and_then(|index| spec.children.get(index));
    if show_detail && let Some(detail) = selection_detail(selected_task, selected_child) {
        let first_line = wrap_line(&detail, spec.width.saturating_sub(2).max(1))
            .into_iter()
            .next()
            .unwrap_or_default();
        visible.push(Line::from(vec![
            Span::raw(EMPTY_GUTTER),
            Span::styled(first_line, Style::default().fg(theme.text_muted)),
        ]));
    }
    let actions = footer_actions(selected_child);
    let hints: Vec<KeyHint<'_>> = actions
        .iter()
        .map(|action| KeyHint {
            key: action.key_name,
            label: &action.label,
        })
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, spec.width, theme);
    visible.push(action_bar.line);
    action_bar
        .hint_ranges
        .into_iter()
        .filter_map(|(start, end, index)| {
            actions.get(index).map(|action| FooterActionHit {
                start,
                end,
                key: action.key,
            })
        })
        .collect()
}

fn selection_detail(task: Option<&TaskSummary>, child: Option<&ChildSummary>) -> Option<String> {
    task.map(|task| task.label.clone())
        .or_else(|| child.map(child_detail))
}

fn child_detail(child: &ChildSummary) -> String {
    let attempt = if child.attempt > 1 {
        format!(" #{}", child.attempt)
    } else {
        String::new()
    };
    let reason = child
        .failure_reason
        .as_deref()
        .map(str::trim)
        .filter(|reason| !reason.is_empty())
        .map_or_default(|reason| format!(" — {reason}"));
    format!("{}{attempt}  {}{reason}", child.agent, child.label)
}

fn footer_actions(child: Option<&ChildSummary>) -> Vec<FooterAction> {
    let enter_label = if child.is_some() {
        t!(HINT_INSPECT)
    } else {
        t!(HINT_EXPAND)
    };
    let resume = child
        .is_some_and(can_resume)
        .then(|| action(Key::Char('r'), "r", t!(HINT_RESUME).to_string()));
    let cancel = child
        .is_some_and(can_cancel)
        .then(|| action(Key::Char('x'), "x", t!(HINT_CANCEL).to_string()));
    std::iter::once(action(Key::Enter, "enter", enter_label.to_string()))
        .chain(resume)
        .chain(cancel)
        .chain(std::iter::once(action(
            Key::Esc,
            "esc",
            t!(HINT_RETURN).to_string(),
        )))
        .collect()
}

fn action(key: Key, key_name: &'static str, label: String) -> FooterAction {
    FooterAction {
        key,
        key_name,
        label,
    }
}
