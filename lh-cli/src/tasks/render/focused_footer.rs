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
        strings::{HINT_BACK, HINT_CANCEL, HINT_EXPAND, HINT_INSPECT, HINT_RESUME},
    },
    terminal::Key,
    theme::Theme,
    transcript::display_width,
    ui::{
        KeyHint, glyphs::EMPTY_GUTTER, render_action_bar_with_hits, truncate_ellipsis, wrap_line,
    },
};

const MAX_DETAIL_ROWS: usize = 2;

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
    shown_detail_rows: usize,
    theme: &Theme,
) -> Vec<FooterActionHit> {
    let selected_task = spec.tasks.get(spec.footer.selection);
    let selected_child = spec
        .footer
        .selection
        .checked_sub(spec.tasks.len())
        .and_then(|index| spec.children.get(index));
    let detail = selection_detail(selected_task, selected_child).unwrap_or_default();
    visible.extend(
        fit_detail(&detail, detail_width(spec.width), shown_detail_rows)
            .into_iter()
            .chain(std::iter::repeat(String::new()))
            .take(shown_detail_rows)
            .map(|text| {
                Line::from(vec![
                    Span::raw(EMPTY_GUTTER),
                    Span::styled(text, Style::default().fg(theme.text_muted)),
                ])
            }),
    );
    let actions = footer_actions(selected_task, selected_child);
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

pub(crate) fn detail_rows(tasks: &[TaskSummary], children: &[ChildSummary], width: usize) -> usize {
    let width = detail_width(width);
    tasks
        .iter()
        .map(|task| task.label.clone())
        .chain(children.iter().map(child_detail))
        .map(|detail| wrap_line(&detail, width).len().min(MAX_DETAIL_ROWS))
        .max()
        .unwrap_or(0)
}

fn detail_width(width: usize) -> usize {
    width.saturating_sub(display_width(EMPTY_GUTTER)).max(1)
}

fn fit_detail(detail: &str, width: usize, rows: usize) -> Vec<String> {
    let mut lines = wrap_line(detail, width);
    if lines.len() > rows && rows > 0 {
        let rest = lines.split_off(rows - 1).join(" ");
        lines.push(truncate_ellipsis(&rest, width));
    }
    lines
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

fn footer_actions(task: Option<&TaskSummary>, child: Option<&ChildSummary>) -> Vec<FooterAction> {
    let enter_label = if child.is_some() {
        t!(HINT_INSPECT)
    } else {
        t!(HINT_EXPAND)
    };
    let resume = child
        .is_some_and(can_resume)
        .then(|| action(Key::Char('r'), "r", t!(HINT_RESUME).to_string()));
    let cancel = (task.is_some() || child.is_some_and(can_cancel))
        .then(|| action(Key::Char('x'), "x", t!(HINT_CANCEL).to_string()));
    std::iter::once(action(Key::Enter, "enter", enter_label.to_string()))
        .chain(resume)
        .chain(cancel)
        .chain(std::iter::once(action(
            Key::Esc,
            "esc",
            t!(HINT_BACK).to_string(),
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
