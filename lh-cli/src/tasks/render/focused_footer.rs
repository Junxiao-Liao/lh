use lh_core::api::session::{ChildSummary, TaskSummary};
use ratatui::{
    style::Style,
    text::{Line, Span},
};
use rust_i18n::t;

use super::footer::{FooterRenderSpec, dock_rows};
use crate::{
    tasks::{
        child_actions::{can_cancel, can_resume},
        strings::{HINT_BACK, HINT_INSPECT, HINT_OUTPUT, HINT_RESUME, HINT_STOP},
    },
    terminal::Key,
    theme::Theme,
    transcript::display_width,
    ui::{
        KeyHint, glyphs::EMPTY_GUTTER, render_action_bar_with_hits, truncate_ellipsis, wrap_line,
    },
};

const MAX_DETAIL_ROWS: usize = 2;
const SCROLLBAR_WIDTH: usize = 1;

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
    let detail = dock_rows(spec.tasks, spec.children)
        .nth(spec.footer.selection)
        .map_or_default(|row| row.text_the_row_cannot_show(row_width(spec.width)));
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

pub(super) fn detail_rows(tasks: &[TaskSummary], children: &[ChildSummary], width: usize) -> usize {
    dock_rows(tasks, children)
        .map(|row| row.text_the_row_cannot_show(row_width(width)))
        .filter(|detail| !detail.is_empty())
        .map(|detail| {
            wrap_line(&detail, detail_width(width))
                .len()
                .min(MAX_DETAIL_ROWS)
        })
        .max()
        .unwrap_or(0)
}

fn row_width(width: usize) -> usize {
    width.saturating_sub(SCROLLBAR_WIDTH)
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

fn footer_actions(task: Option<&TaskSummary>, child: Option<&ChildSummary>) -> Vec<FooterAction> {
    let enter_label = if child.is_some() {
        t!(HINT_INSPECT)
    } else {
        t!(HINT_OUTPUT)
    };
    let resume = child
        .is_some_and(can_resume)
        .then(|| action(Key::Char('r'), "r", t!(HINT_RESUME).to_string()));
    let is_running = task.is_some_and(|task| task.state.is_active());
    let stop = (is_running || child.is_some_and(can_cancel))
        .then(|| action(Key::Char('x'), "x", t!(HINT_STOP).to_string()));
    std::iter::once(action(Key::Enter, "enter", enter_label.to_string()))
        .chain(resume)
        .chain(stop)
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
