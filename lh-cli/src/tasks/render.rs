use lh_core::api::session::{TaskState, TaskSummary};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::{
    FooterState,
    strings::{
        HEADER, HEADER_MORE, HINT_INSPECT, HINT_RESUME, OUTPUT_COMMAND_TITLE, OUTPUT_EMPTY,
        RESUMABLE_BADGE,
    },
};
use crate::{
    theme::Theme,
    ui::{
        KeyHint, PanelTone, RenderedActionBar, box_lines,
        glyphs::{
            BACKGROUND, EMPTY_GUTTER, FAIL, FOCUS_GUTTER, HAIRLINE, INFO, INTERRUPTED, OK, QUEUED,
            SPINNER_FRAMES,
        },
        render_action_bar_with_hits, truncate_ellipsis,
    },
};

fn status_color(state: TaskState, theme: &Theme) -> ratatui::style::Color {
    match state {
        TaskState::Running => theme.accent,
        TaskState::Queued => theme.text_muted,
        TaskState::Completed => theme.success,
        TaskState::Failed => theme.error,
        TaskState::Interrupted => theme.warning,
        TaskState::Unknown => theme.text_muted,
    }
}

fn status_glyph(state: TaskState, tick: u64, background: bool) -> &'static str {
    match state {
        TaskState::Running if background => BACKGROUND,
        TaskState::Running => SPINNER_FRAMES[(tick as usize / 2) % SPINNER_FRAMES.len()],
        TaskState::Queued => QUEUED,
        TaskState::Completed => OK,
        TaskState::Failed => FAIL,
        TaskState::Interrupted => INTERRUPTED,
        TaskState::Unknown => INFO,
    }
}

#[allow(clippy::too_many_arguments)]
fn render_task_row(
    selected: bool,
    state: TaskState,
    state_label: &str,
    prefix_tag: Option<&str>,
    label: &str,
    width: usize,
    theme: &Theme,
    tick: u64,
    background: bool,
) -> Line<'static> {
    let color = status_color(state, theme);
    let glyph = status_glyph(state, tick, background);
    let marker = if selected { FOCUS_GUTTER } else { EMPTY_GUTTER };
    let marker_style = if selected {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
    };
    let glyph_style = Style::default().fg(color).add_modifier(Modifier::BOLD);
    let label_style = if selected {
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };

    let state_w = state_label.width();
    let tag_text = prefix_tag.map(|tag| format!("{tag}  ")).unwrap_or_default();
    let fixed_w = marker.width() + glyph.width() + 1 + tag_text.width() + 2 + state_w;
    let label_budget = width.saturating_sub(fixed_w).max(1);
    let fitted_label = truncate_ellipsis(label, label_budget);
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
        state_label.to_owned(),
        Style::default().fg(status_color(state, theme)),
    ));
    let used_width =
        marker.width() + glyph.width() + 1 + tag_width + fitted_label_width + 2 + state_w;
    let padding = width.saturating_sub(used_width);
    if padding > 0 {
        spans.push(Span::styled(
            " ".repeat(padding),
            if selected {
                Style::default().bg(theme.row_focus_bg)
            } else {
                Style::default()
            },
        ));
    }
    if selected && theme.row_focus_bg != ratatui::style::Color::Reset {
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

#[allow(clippy::too_many_arguments)]
pub fn footer_lines(
    tasks: &[TaskSummary],
    children: &[lh_core::api::session::ChildSummary],
    footer: &FooterState,
    width: usize,
    max_height: usize,
    theme: &Theme,
    tick: u64,
) -> RenderedFooter {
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
    let overflow = len > item_budget && visible_count > 0;
    let row_width = if overflow {
        width.saturating_sub(1).max(1)
    } else {
        width
    };

    let mut visible_items = Vec::new();
    for (index, task) in tasks.iter().enumerate().skip(start).take(visible_count) {
        let selected = footer.focused && index == footer.selection;
        visible_items.push((
            index,
            render_task_row(
                selected,
                task.state,
                task.state.as_str(),
                None,
                &task.label,
                row_width,
                theme,
                tick,
                matches!(task.disposition, lh_core::api::session::TaskDisposition::Background),
            ),
        ));
    }
    let child_start = start.saturating_sub(tasks.len());
    let child_end = start
        .saturating_add(visible_count)
        .saturating_sub(tasks.len())
        .min(children.len());
    for (child_index, child) in children
        .iter()
        .enumerate()
        .skip(child_start)
        .take(child_end.saturating_sub(child_start))
    {
        let index = tasks.len() + child_index;
        let selected = footer.focused && index == footer.selection;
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
                selected,
                child.state,
                &state_label,
                Some(&tag),
                &child.label,
                row_width,
                theme,
                tick,
                matches!(child.disposition, lh_core::api::session::ChildDisposition::Background),
            ),
        ));
    }

    let mut rows: Vec<(usize, usize)> = visible_items
        .iter()
        .enumerate()
        .map(|(row, (index, _))| (row, *index))
        .collect();
    let mut visible: Vec<Line<'static>> = visible_items.into_iter().map(|(_, line)| line).collect();
    let hidden = len.saturating_sub(visible.len());
    let title = if hidden > 0 {
        format!(" {} ", t!(HEADER_MORE, count = len, hidden = hidden))
    } else {
        format!(" {} ", t!(HEADER, count = len))
    };
    let cue = if !footer.focused && len > 0 && width >= 10 {
        t!("tasks.cue").to_string()
    } else {
        String::new()
    };
    let cue_width = UnicodeWidthStr::width(cue.as_str());
    let title_width = UnicodeWidthStr::width(title.as_str());
    let title_budget = width.saturating_sub(cue_width + 2).max(1);
    let header_border = if footer.focused {
        theme.border_focus
    } else {
        theme.border
    };
    let mut header = vec![
        Span::styled(HAIRLINE, Style::default().fg(header_border)),
        Span::styled(
            truncate_ellipsis(&title, title_budget),
            Style::default()
                .fg(if footer.focused {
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
    visible.insert(0, Line::from(header));
    for row in &mut rows {
        row.0 += 1;
    }
    if footer.focused {
        let selected_task = tasks.get(footer.selection);
        let selected_child = footer
            .selection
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
            child.resumable
                && matches!(child.state, TaskState::Interrupted | TaskState::Failed)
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
        return RenderedFooter {
            lines: visible,
            rows,
            offset: start,
            total_items: len,
            action_bar: Some(action_bar),
        };
    }
    RenderedFooter {
        lines: visible,
        rows,
        offset: start,
        total_items: len,
        action_bar: None,
    }
}

pub fn output_lines(
    task: &super::output::TaskOutput,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let width = width.max(1);
    let inner_width = width.saturating_sub(4).max(1);
    let summary = &task.summary;
    let status_color = status_color(summary.state, theme);
    let label_line = summary.label.lines().next().unwrap_or("");
    let heading_spans = vec![
        Span::styled(
            label_line.to_owned(),
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            summary.task_id.as_str().to_owned(),
            Style::default().fg(theme.text_faint),
        ),
    ];
    let mut metadata_rows: Vec<Line<'static>> = crate::ui::wrap_spans(&heading_spans, inner_width)
        .into_iter()
        .map(Line::from)
        .collect();
    let mut details = vec![
        Span::styled(
            if summary.state == lh_core::api::session::TaskState::Running {
                let spinner = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"]
                    [((crate::engine::now_ms().0 / 120) % 10) as usize];
                format!("{spinner} {}", summary.state.as_str())
            } else {
                summary.state.as_str().to_owned()
            },
            Style::default()
                .fg(status_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            summary.disposition.as_str().to_owned(),
            Style::default().fg(theme.text_muted),
        ),
    ];
    if let Some(exit_code) = summary.exit_code {
        details.push(Span::raw("  "));
        details.push(Span::styled(
            t!("tasks.exit_code", code = exit_code).to_string(),
            Style::default().fg(theme.text_muted),
        ));
    }
    if let Some(duration_ms) = task.duration_ms(crate::engine::now_ms()) {
        details.push(Span::raw("  "));
        details.push(Span::styled(
            t!(
                "tasks.output_duration",
                duration = format_duration_ms(duration_ms)
            )
            .to_string(),
            Style::default().fg(theme.text_faint),
        ));
    }
    metadata_rows.push(Line::from(details));
    let metadata = box_lines(
        Some(t!("tasks.output_box_title").as_ref()),
        None,
        metadata_rows,
        width,
        false,
        PanelTone::Default,
        theme,
    );

    let mut body = Vec::new();
    match task.output.as_deref().filter(|text| !text.is_empty()) {
        Some(text) => {
            let body_style = Style::default().fg(theme.text);
            for line in text.lines() {
                for wrapped in crate::transcript::wrap_line(line, inner_width.max(1)) {
                    body.push(Line::from(Span::styled(wrapped, body_style)));
                }
            }
        }
        None => body.push(Line::from(Span::styled(
            t!(OUTPUT_EMPTY).to_string(),
            Style::default().fg(theme.text_muted),
        ))),
    }
    let output = box_lines(
        Some(t!("tasks.output_body_title").as_ref()),
        None,
        body,
        width,
        false,
        PanelTone::Default,
        theme,
    );
    let mut lines = metadata;
    if !task.command.trim().is_empty() {
        let command_style = Style::default().fg(theme.text);
        let command_body: Vec<Line<'static>> = task
            .command
            .lines()
            .flat_map(|line| crate::transcript::wrap_line(line, inner_width.max(1)))
            .map(|wrapped| Line::from(Span::styled(wrapped, command_style)))
            .collect();
        let command_box = box_lines(
            Some(t!(OUTPUT_COMMAND_TITLE).as_ref()),
            None,
            command_body,
            width,
            false,
            PanelTone::Default,
            theme,
        );
        lines.push(Line::default());
        lines.extend(command_box);
    }
    lines.push(Line::default());
    lines.extend(output);
    lines
}

fn format_duration_ms(duration_ms: u64) -> String {
    if duration_ms < 1000 {
        format!("{duration_ms}ms")
    } else if duration_ms < 60_000 {
        format!("{:.1}s", duration_ms as f64 / 1000.0)
    } else {
        format!(
            "{}m {:02}s",
            duration_ms / 60_000,
            (duration_ms / 1000) % 60
        )
    }
}
