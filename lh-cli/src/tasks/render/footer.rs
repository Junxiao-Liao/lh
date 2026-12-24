use lh_core::api::session::{
    ChildDisposition, ChildSummary, TaskDisposition, TaskState, TaskSummary,
};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::status_color;
use crate::{
    tasks::{
        FooterState,
        strings::{HEADER, HEADER_MORE, HINT_INSPECT, HINT_RESUME, RESUMABLE_BADGE},
    },
    theme::Theme,
    ui::{
        KeyHint, RenderedActionBar,
        glyphs::{
            BACKGROUND, EMPTY_GUTTER, FAIL, FOCUS_GUTTER, HAIRLINE, INFO, INTERRUPTED, OK, QUEUED,
            SPINNER_FRAMES,
        },
        render_action_bar_with_hits, truncate_ellipsis,
    },
};

struct TaskRowSpec<'a> {
    selected: bool,
    state: TaskState,
    state_label: &'a str,
    prefix_tag: Option<&'a str>,
    label: &'a str,
    width: usize,
    tick: u64,
    background: bool,
}

fn status_glyph(state: TaskState, tick: u64, background: bool) -> &'static str {
    match state {
        TaskState::Running if background => BACKGROUND,
        TaskState::Running => SPINNER_FRAMES
            .get((tick as usize / 2) % SPINNER_FRAMES.len())
            .copied()
            .unwrap_or("⠋"),
        TaskState::Queued => QUEUED,
        TaskState::Completed => OK,
        TaskState::Failed => FAIL,
        TaskState::Interrupted => INTERRUPTED,
        TaskState::Unknown => INFO,
    }
}

fn render_task_row(spec: &TaskRowSpec<'_>, theme: &Theme) -> Line<'static> {
    let color = status_color(spec.state, theme);
    let glyph = status_glyph(spec.state, spec.tick, spec.background);
    let marker = if spec.selected {
        FOCUS_GUTTER
    } else {
        EMPTY_GUTTER
    };
    let marker_style = if spec.selected {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
    };
    let glyph_style = Style::default().fg(color).add_modifier(Modifier::BOLD);
    let label_style = if spec.selected {
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };

    let state_w = spec.state_label.width();
    let tag_text = spec.prefix_tag.map_or_default(|tag| format!("{tag}  "));
    let fixed_w = marker.width() + glyph.width() + 1 + tag_text.width() + 2 + state_w;
    let label_budget = spec.width.saturating_sub(fixed_w).max(1);
    let fitted_label = truncate_ellipsis(spec.label, label_budget);
    let fitted_label_width = fitted_label.width();
    let tag_width = tag_text.width();

    let mut spans = vec![
        Span::styled(marker, marker_style),
        Span::styled(format!("{glyph} "), glyph_style),
    ];
    if !tag_text.is_empty() {
        spans.push(Span::styled(
            tag_text,
            Style::default().fg(theme.text_faint),
        ));
    }
    spans.push(Span::styled(fitted_label, label_style));
    spans.push(Span::raw("  "));
    spans.push(Span::styled(
        spec.state_label.to_owned(),
        Style::default().fg(status_color(spec.state, theme)),
    ));
    let used_width =
        marker.width() + glyph.width() + 1 + tag_width + fitted_label_width + 2 + state_w;
    let padding = spec.width.saturating_sub(used_width);
    if padding > 0 {
        spans.push(Span::styled(
            " ".repeat(padding),
            if spec.selected {
                Style::default().bg(theme.row_focus_bg)
            } else {
                Style::default()
            },
        ));
    }
    if spec.selected && theme.row_focus_bg != ratatui::style::Color::Reset {
        for span in &mut spans {
            span.style = span.style.patch(Style::default().bg(theme.row_focus_bg));
        }
    }
    Line::from(spans)
}

pub struct RenderedFooter {
    pub lines: Vec<Line<'static>>,
    pub rows: Vec<(usize, usize)>,
    pub offset: usize,
    pub total_items: usize,
    pub action_bar: Option<RenderedActionBar>,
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
    let show_detail = footer.focused && max_height >= 4;
    let chrome_rows = if footer.focused {
        2 + usize::from(show_detail)
    } else {
        1
    };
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
    let action_bar = if footer.focused {
        Some(append_focused_footer(
            &mut visible,
            spec,
            show_detail,
            theme,
        ))
    } else {
        None
    };
    RenderedFooter {
        lines: visible,
        rows,
        offset: start,
        total_items: len,
        action_bar,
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
    let mut visible_items = Vec::new();
    for (index, task) in spec
        .tasks
        .iter()
        .enumerate()
        .skip(start)
        .take(visible_count)
    {
        let selected = spec.footer.focused && index == spec.footer.selection;
        visible_items.push((
            index,
            render_task_row(
                &TaskRowSpec {
                    selected,
                    state: task.state,
                    state_label: task.state.as_str(),
                    prefix_tag: None,
                    label: &task.label,
                    width: row_width,
                    tick,
                    background: matches!(task.disposition, TaskDisposition::Background),
                },
                theme,
            ),
        ));
    }
    let child_start = start.saturating_sub(spec.tasks.len());
    let child_end = start
        .saturating_add(visible_count)
        .saturating_sub(spec.tasks.len())
        .min(spec.children.len());
    for (child_index, child) in spec
        .children
        .iter()
        .enumerate()
        .skip(child_start)
        .take(child_end.saturating_sub(child_start))
    {
        let index = spec.tasks.len() + child_index;
        let selected = spec.footer.focused && index == spec.footer.selection;
        let tag = if child.attempt > 1 {
            format!("{} #{}", child.agent, child.attempt)
        } else {
            child.agent.clone()
        };
        let state_label = if child.resumable
            && matches!(child.state, TaskState::Interrupted | TaskState::Failed)
        {
            format!("{} ({})", child.state.as_str(), t!(RESUMABLE_BADGE))
        } else {
            child.state.as_str().to_owned()
        };
        visible_items.push((
            index,
            render_task_row(
                &TaskRowSpec {
                    selected,
                    state: child.state,
                    state_label: &state_label,
                    prefix_tag: Some(&tag),
                    label: &child.label,
                    width: row_width,
                    tick,
                    background: matches!(child.disposition, ChildDisposition::Background),
                },
                theme,
            ),
        ));
    }
    let rows = visible_items
        .iter()
        .enumerate()
        .map(|(row, (index, _))| (row, *index))
        .collect();
    let lines = visible_items.into_iter().map(|(_, line)| line).collect();
    (rows, lines)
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

fn append_focused_footer(
    visible: &mut Vec<Line<'static>>,
    spec: &FooterRenderSpec<'_>,
    show_detail: bool,
    theme: &Theme,
) -> RenderedActionBar {
    let FooterRenderSpec {
        tasks,
        children,
        footer,
        width,
        ..
    } = *spec;
    let selection = footer.selection;
    let selected_task = tasks.get(selection);
    let selected_child = selection
        .checked_sub(tasks.len())
        .and_then(|idx| children.get(idx));
    if show_detail {
        let detail = match (selected_task, selected_child) {
            (Some(task), _) => Some(task.label.clone()),
            (None, Some(child)) => {
                let mut text = if child.attempt > 1 {
                    format!("{} #{}  {}", child.agent, child.attempt, child.label)
                } else {
                    format!("{}  {}", child.agent, child.label)
                };
                if let Some(reason) = child.failure_reason.as_deref()
                    && !reason.trim().is_empty()
                {
                    text.push_str(" — ");
                    text.push_str(reason.trim());
                }
                Some(text)
            }
            _ => None,
        };
        if let Some(detail) = detail {
            let first_line = crate::ui::wrap_line(&detail, width.saturating_sub(2).max(1))
                .into_iter()
                .next()
                .unwrap_or_default();
            visible.push(Line::from(vec![
                Span::raw(EMPTY_GUTTER),
                Span::styled(first_line, Style::default().fg(theme.text_muted)),
            ]));
        }
    }
    let enter_label = if selected_child.is_some() {
        t!(HINT_INSPECT).to_string()
    } else {
        t!("tasks.hint_expand").to_string()
    };
    let resume_label = t!(HINT_RESUME).to_string();
    let return_label = t!("tasks.hint_return").to_string();
    let can_resume = selected_child.is_some_and(|child| {
        child.resumable && matches!(child.state, TaskState::Interrupted | TaskState::Failed)
    });
    let action_bar = if can_resume {
        let hints = [
            KeyHint {
                key: "enter",
                label: &enter_label,
            },
            KeyHint {
                key: "r",
                label: &resume_label,
            },
            KeyHint {
                key: "esc",
                label: &return_label,
            },
        ];
        render_action_bar_with_hits(&hints, width, theme)
    } else {
        let hints = [
            KeyHint {
                key: "enter",
                label: &enter_label,
            },
            KeyHint {
                key: "esc",
                label: &return_label,
            },
        ];
        render_action_bar_with_hits(&hints, width, theme)
    };
    visible.push(action_bar.line.clone());
    action_bar
}
