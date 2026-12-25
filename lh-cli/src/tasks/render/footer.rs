use lh_core::api::session::{ChildSummary, TaskSummary};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::{
    focused_footer::{FooterActionHit, append_focused_footer, detail_rows},
    row::{TaskRow, TaskRowView},
};
use crate::{
    tasks::{
        FooterState,
        strings::{HEADER, HEADER_MORE},
    },
    theme::Theme,
    ui::{glyphs::HAIRLINE, truncate_ellipsis},
};

const MIN_FOCUSED_HEIGHT: usize = 3;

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

pub fn footer_lines(spec: &FooterRenderSpec<'_>, theme: &Theme, tick: u64) -> RenderedFooter {
    let FooterRenderSpec {
        tasks,
        children,
        footer,
        width,
        max_height,
    } = *spec;
    let len = tasks.len() + children.len();
    let shown_detail_rows = if footer.focused {
        detail_rows(tasks, children, width).min(max_height.saturating_sub(MIN_FOCUSED_HEIGHT))
    } else {
        0
    };
    let chrome_rows = 1 + usize::from(footer.focused) + shown_detail_rows;
    let item_budget = max_height.saturating_sub(chrome_rows).min(4);
    let follow = if len <= item_budget || item_budget == 0 {
        0
    } else {
        footer
            .selection
            .saturating_sub(item_budget / 2)
            .min(len - item_budget)
    };
    let start = footer
        .scroll_offset
        .unwrap_or(follow)
        .min(len.saturating_sub(item_budget));
    let visible_count = len.saturating_sub(start).min(item_budget);
    let row_width = if len > item_budget && visible_count > 0 {
        width.saturating_sub(1).max(1)
    } else {
        width
    };
    let (mut rows, mut visible) =
        render_visible_items(spec, start, visible_count, row_width, theme, tick);
    let hidden = len.saturating_sub(visible.len());
    visible.insert(
        0,
        footer_header_line(footer.focused, len, hidden, width, theme),
    );
    for row in &mut rows {
        row.0 += 1;
    }
    let action_hits = if footer.focused {
        append_focused_footer(&mut visible, spec, shown_detail_rows, theme)
    } else {
        Vec::new()
    };
    RenderedFooter {
        lines: visible,
        rows,
        offset: start,
        total_items: len,
        action_hits,
    }
}

fn render_visible_items(
    spec: &FooterRenderSpec<'_>,
    start: usize,
    visible_count: usize,
    row_width: usize,
    theme: &Theme,
    tick: u64,
) -> (Vec<(usize, usize)>, Vec<Line<'static>>) {
    dock_rows(spec.tasks, spec.children)
        .enumerate()
        .skip(start)
        .take(visible_count)
        .enumerate()
        .map(|(row, (index, item))| {
            let view = TaskRowView {
                selected: spec.footer.focused && index == spec.footer.selection,
                width: row_width,
                tick,
            };
            ((row, index), item.render(&view, theme))
        })
        .unzip()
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

fn footer_header_line(
    focused: bool,
    len: usize,
    hidden: usize,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let title = if hidden > 0 {
        format!(" {} ", t!(HEADER_MORE, count = len, hidden = hidden))
    } else {
        format!(" {} ", t!(HEADER, count = len))
    };
    let cue = if !focused && len > 0 && width >= 10 {
        t!("tasks.cue").to_string()
    } else {
        String::new()
    };
    let cue_width = UnicodeWidthStr::width(cue.as_str());
    let title_width = UnicodeWidthStr::width(title.as_str());
    let title_budget = width.saturating_sub(cue_width + 2).max(1);
    let header_border = if focused {
        theme.border_focus
    } else {
        theme.border
    };
    let mut header = vec![
        Span::styled(HAIRLINE, Style::default().fg(header_border)),
        Span::styled(
            truncate_ellipsis(&title, title_budget),
            Style::default()
                .fg(if focused {
                    theme.accent
                } else {
                    theme.text_muted
                })
                .add_modifier(Modifier::BOLD),
        ),
    ];
    let used = 1 + title_width.min(title_budget) + cue_width;
    if used < width {
        header.push(Span::styled(
            HAIRLINE.repeat(width - used),
            Style::default().fg(header_border),
        ));
    }
    if !cue.is_empty() {
        header.push(Span::styled(cue, Style::default().fg(theme.text_faint)));
    }
    Line::from(header)
}
