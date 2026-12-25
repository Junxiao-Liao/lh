use lh_core::api::session::{ChildSummary, TaskState, TaskSummary};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    focused_footer::{FooterActionHit, append_focused_footer, detail_rows},
    row::{TaskRow, TaskRowView},
    status_color,
};
use crate::{
    tasks::{
        FooterState,
        strings::{CUE, HEADER},
    },
    theme::Theme,
    ui::{display_width, glyphs::HAIRLINE, spans_display_width, truncate_spans_ellipsis},
};

const MIN_FOCUSED_HEIGHT: usize = 3;
const MOST_ROWS: usize = 4;
const SHOWN_STATES: [TaskState; 6] = [
    TaskState::Running,
    TaskState::Queued,
    TaskState::Failed,
    TaskState::Interrupted,
    TaskState::Completed,
    TaskState::Unknown,
];

pub struct RenderedFooter {
    pub lines: Vec<Line<'static>>,
    pub rows: Vec<(usize, usize)>,
    pub offset: usize,
    pub total_items: usize,
    pub action_hits: Vec<FooterActionHit>,
}

pub struct FooterRenderSpec<'a> {
    pub tasks: &'a [TaskSummary],
    pub children: &'a [ChildSummary],
    pub footer: &'a FooterState,
    pub width: usize,
    pub max_height: usize,
}

pub fn footer_height(
    tasks: &[TaskSummary],
    children: &[ChildSummary],
    focused: bool,
    width: usize,
) -> usize {
    if tasks.is_empty() && children.is_empty() {
        return 0;
    }
    let rows = shown_rows(tasks, children, focused).len().min(MOST_ROWS);
    let below = if focused {
        detail_rows(tasks, children, width) + 1
    } else {
        0
    };
    1 + rows + below
}

pub fn footer_lines(spec: &FooterRenderSpec<'_>, theme: &Theme, tick: u64) -> RenderedFooter {
    let FooterRenderSpec {
        tasks,
        children,
        footer,
        width,
        max_height,
    } = *spec;
    let shown = shown_rows(tasks, children, footer.focused);
    let shown_detail_rows = if footer.focused {
        detail_rows(tasks, children, width).min(max_height.saturating_sub(MIN_FOCUSED_HEIGHT))
    } else {
        0
    };
    let chrome_rows = 1 + usize::from(footer.focused) + shown_detail_rows;
    let item_budget = max_height.saturating_sub(chrome_rows).min(MOST_ROWS);
    let last_start = shown.len().saturating_sub(item_budget);
    let start = footer
        .scroll_offset
        .unwrap_or_else(|| footer.selection.saturating_sub(item_budget / 2))
        .min(last_start);
    let row_width = if shown.len() > item_budget {
        width.saturating_sub(1).max(1)
    } else {
        width
    };
    let visible = shown.iter().skip(start).take(item_budget).enumerate();
    let (rows, item_lines): (Vec<_>, Vec<_>) = visible
        .map(|(offset, (index, row))| {
            let view = TaskRowView {
                selected: footer.focused && *index == footer.selection,
                width: row_width,
                tick,
            };
            ((offset + 1, *index), row.render(&view, theme))
        })
        .unzip();
    let mut lines = vec![footer_header_line(spec, theme)];
    lines.extend(item_lines);
    let action_hits = if footer.focused {
        append_focused_footer(&mut lines, spec, shown_detail_rows, theme)
    } else {
        Vec::new()
    };
    RenderedFooter {
        lines,
        rows,
        offset: start,
        total_items: shown.len(),
        action_hits,
    }
}

fn shown_rows(
    tasks: &[TaskSummary],
    children: &[ChildSummary],
    focused: bool,
) -> Vec<(usize, TaskRow)> {
    dock_rows(tasks, children)
        .enumerate()
        .filter(|(_, row)| focused || row.state().is_active())
        .collect()
}

pub(super) fn dock_rows(
    tasks: &[TaskSummary],
    children: &[ChildSummary],
) -> impl Iterator<Item = TaskRow> {
    tasks
        .iter()
        .map(TaskRow::from)
        .chain(children.iter().map(TaskRow::from))
}

fn footer_header_line(spec: &FooterRenderSpec<'_>, theme: &Theme) -> Line<'static> {
    let focused = spec.footer.focused;
    let (border_color, title_color) = if focused {
        (theme.border_focus, theme.accent)
    } else {
        (theme.border, theme.text_muted)
    };
    let border = Style::default().fg(border_color);
    let title = Style::default().fg(title_color);
    let mut spans = vec![
        Span::styled(HAIRLINE, border),
        Span::styled(
            format!(" {}", t!(HEADER)),
            title.add_modifier(Modifier::BOLD),
        ),
    ];
    for (state, count) in counts_by_state(spec) {
        let color = if state.is_active() || state == TaskState::Completed {
            title_color
        } else {
            status_color(state, theme)
        };
        spans.push(Span::styled(" · ", title));
        spans.push(Span::styled(
            format!("{count} {}", state.as_str()),
            Style::default().fg(color),
        ));
    }
    spans.push(Span::raw(" "));
    let cue = if focused {
        String::new()
    } else {
        t!(CUE).to_string()
    };
    let title_width = spec.width.saturating_sub(display_width(&cue) + 1);
    let mut spans = truncate_spans_ellipsis(spans, title_width);
    let line = spec
        .width
        .saturating_sub(spans_display_width(&spans) + display_width(&cue));
    spans.push(Span::styled(HAIRLINE.repeat(line), border));
    spans.push(Span::styled(cue, Style::default().fg(theme.text_faint)));
    Line::from(spans)
}

fn counts_by_state(spec: &FooterRenderSpec<'_>) -> Vec<(TaskState, usize)> {
    let states: Vec<TaskState> = dock_rows(spec.tasks, spec.children)
        .map(|row| row.state())
        .collect();
    SHOWN_STATES
        .into_iter()
        .map(|shown| {
            let count = states.iter().filter(|state| **state == shown).count();
            (shown, count)
        })
        .filter(|(_, count)| *count > 0)
        .collect()
}
