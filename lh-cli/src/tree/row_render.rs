use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

use super::{
    state::TreeState,
    strings,
    types::{FlatTreeRow, RewindAction, TreeNode, TreeRowKind},
};
use crate::{
    theme::Theme,
    ui::{display_width, glyphs, tr, truncate_ellipsis, wrap_line},
};

const MAX_PREVIEW_LINES: usize = 5;

pub(crate) struct RenderedTreeRow {
    pub line: Line<'static>,
    pub chevron_start: usize,
    pub chevron_end: usize,
}

pub(crate) fn tree_key_lines(width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let keys = [
        tr(strings::KEYS_MOVE),
        tr(strings::KEYS_FOLD),
        tr(strings::KEYS_JUMP),
        tr(strings::KEYS_FILTER),
        tr(strings::KEYS_SEARCH),
        tr(strings::KEYS_REWIND),
    ];
    let content_width = width
        .saturating_sub(display_width(glyphs::EMPTY_GUTTER))
        .max(1);
    let mut lines = Vec::new();
    for text in keys {
        for (part_index, segment) in wrap_line(&text, content_width).into_iter().enumerate() {
            let gutter = if part_index == 0 {
                glyphs::EMPTY_GUTTER
            } else {
                glyphs::CONTENT_GUTTER
            };
            lines.push(Line::from(vec![
                Span::styled(gutter, Style::default().fg(theme.text_faint)),
                Span::styled(segment, Style::default().fg(theme.text_muted)),
            ]));
        }
    }
    lines
}

pub(crate) fn build_preview_lines(
    state: &TreeState,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let Some(node) = state.selected_node() else {
        return Vec::new();
    };
    let wrap_width = width.saturating_sub(6).max(12);
    let mut lines = Vec::new();
    let mut remaining = MAX_PREVIEW_LINES;
    if let Some(rationale) = rewind_rationale(node) {
        for segment in wrap_line(&rationale, wrap_width).into_iter().take(2) {
            if remaining == 0 {
                return lines;
            }
            remaining -= 1;
            lines.push(preview_line(segment, theme.accent_secondary, theme));
        }
    }
    let text = node.preview.trim();
    if !text.is_empty() {
        for source in text.lines() {
            for mut segment in wrap_line(source, wrap_width) {
                if remaining == 0 {
                    return lines;
                }
                remaining -= 1;
                if remaining == 0 {
                    segment = truncate_ellipsis(&segment, wrap_width);
                }
                lines.push(preview_line(segment, theme.text_muted, theme));
            }
        }
    }
    lines
}

fn preview_line(segment: String, color: Color, theme: &Theme) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            glyphs::CONTENT_GUTTER,
            Style::default().fg(theme.text_faint),
        ),
        Span::styled(segment, Style::default().fg(color)),
    ])
}

fn rewind_rationale(node: &TreeNode) -> Option<String> {
    match &node.rewind {
        RewindAction::EditUser { .. } => Some(tr(strings::REWIND_EDIT)),
        RewindAction::RewindTo(_) => Some(tr(strings::REWIND_CONTINUE)),
        RewindAction::Unavailable(reason) => Some((*reason).to_owned()),
    }
}

pub(crate) fn render_tree_row(
    row: &FlatTreeRow,
    node: &TreeNode,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> RenderedTreeRow {
    if width == 0 {
        return RenderedTreeRow {
            line: Line::default(),
            chevron_start: 0,
            chevron_end: 0,
        };
    }
    let mut spans = Vec::new();
    let (cursor, cursor_style) = if focused {
        (
            glyphs::FOCUS_GUTTER,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        (glyphs::EMPTY_GUTTER, Style::default())
    };
    spans.push(Span::styled(cursor, cursor_style));
    let mut used = display_width(cursor);

    let pipe_style = Style::default().fg(theme.text_faint);
    for &(_, draw_pipe) in &row.gutters {
        let seg = if draw_pipe {
            glyphs::TREE_PIPE
        } else {
            glyphs::TREE_SPACE
        };
        spans.push(Span::styled(seg, pipe_style));
        used += display_width(seg);
    }
    if row.show_connector {
        let connector = if row.is_last {
            glyphs::TREE_LAST
        } else {
            glyphs::TREE_BRANCH
        };
        spans.push(Span::styled(connector, pipe_style));
        used += display_width(connector);
    }

    let chevron_start = used;
    if row.foldable {
        let fold_glyph = if row.folded {
            glyphs::COLLAPSED
        } else {
            glyphs::EXPANDED
        };
        spans.push(Span::styled(
            fold_glyph,
            Style::default().fg(if focused {
                theme.text_muted
            } else {
                theme.text_faint
            }),
        ));
        used += display_width(fold_glyph);
    }
    let chevron_end = used;

    if row.on_active_path {
        spans.push(Span::styled(
            "▌ ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    } else {
        spans.push(Span::raw(glyphs::EMPTY_GUTTER));
    }
    used += display_width("▌ ");

    let time_text = format_hh_mm(node.timestamp_ms);
    let mut right_spans = Vec::new();
    let mut right_width = 0usize;
    if row.is_active_leaf {
        let here = tr(strings::HERE);
        right_spans.push(Span::styled(
            here.clone(),
            Style::default().fg(theme.accent),
        ));
        right_spans.push(Span::raw("    "));
        right_width += display_width(&here) + 4;
    }
    right_spans.push(Span::styled(
        time_text.clone(),
        Style::default().fg(theme.text_faint),
    ));
    right_width += display_width(&time_text);

    let right_limit = width.saturating_sub(1).max(1);
    let show_right = right_limit > used + right_width + 6;
    let body_limit = if show_right {
        right_limit - right_width - 2
    } else {
        right_limit
    };
    if node.kind == TreeRowKind::Compaction {
        let marker = format!(
            "{}{}{} {} {}{}{}",
            glyphs::HAIRLINE,
            glyphs::HAIRLINE,
            glyphs::HAIRLINE,
            node.summary,
            glyphs::HAIRLINE,
            glyphs::HAIRLINE,
            glyphs::HAIRLINE
        );
        let clipped = truncate_ellipsis(&marker, body_limit.saturating_sub(used));
        used += display_width(&clipped);
        spans.push(Span::styled(clipped, Style::default().fg(theme.text_muted)));
    } else {
        let (tag_label, tag_style, text_style) = row_styles(node.kind, focused, theme);
        spans.push(Span::styled(tag_label.clone(), tag_style));
        used += display_width(&tag_label);
        if matches!(
            node.kind,
            TreeRowKind::Tool | TreeRowKind::ToolResult | TreeRowKind::SubtaskReport
        ) {
            let (status_glyph, status_color) = match node.tool_ok {
                Some(true) => (glyphs::OK, theme.success),
                Some(false) => (glyphs::FAIL, theme.error),
                None => (glyphs::INFO, theme.text_muted),
            };
            let status_token = format!("{status_glyph} ");
            spans.push(Span::styled(
                status_token.clone(),
                Style::default().fg(status_color),
            ));
            used += display_width(&status_token);
        }
        let summary_budget = body_limit.saturating_sub(used);
        if summary_budget > 0 {
            let summary = truncate_ellipsis(&node.summary, summary_budget);
            used += display_width(&summary);
            spans.push(Span::styled(summary, text_style));
        }
    }
    if show_right && used < right_limit && right_limit - used >= right_width {
        let gap = right_limit - used - right_width;
        spans.push(Span::raw(" ".repeat(gap)));
        spans.extend(right_spans);
    }
    if focused {
        for span in &mut spans {
            span.style = span.style.patch(Style::default().bg(theme.row_focus_bg));
        }
        let used_width: usize = spans
            .iter()
            .map(|span| display_width(span.content.as_ref()))
            .sum();
        if used_width < width {
            spans.push(Span::styled(
                " ".repeat(width - used_width),
                Style::default().bg(theme.row_focus_bg),
            ));
        }
    }
    RenderedTreeRow {
        line: Line::from(spans),
        chevron_start,
        chevron_end,
    }
}

fn row_styles(kind: TreeRowKind, focused: bool, theme: &Theme) -> (String, Style, Style) {
    let strong = Style::default()
        .fg(theme.text_strong)
        .add_modifier(Modifier::BOLD);
    match kind {
        TreeRowKind::User => (
            role_label(strings::ROLE_USER),
            Style::default().fg(theme.accent_secondary),
            strong,
        ),
        TreeRowKind::Assistant => (
            role_label(strings::ROLE_ASSISTANT),
            Style::default().fg(theme.accent),
            if focused {
                strong
            } else {
                Style::default().fg(theme.text)
            },
        ),
        TreeRowKind::Tool => (
            role_label(strings::ROLE_TOOL),
            Style::default().fg(theme.warning),
            if focused {
                strong
            } else {
                Style::default().fg(theme.text_muted)
            },
        ),
        TreeRowKind::Thinking => (
            role_label(strings::ROLE_THINKING),
            Style::default().fg(theme.text_faint),
            Style::default()
                .fg(theme.text_faint)
                .add_modifier(Modifier::ITALIC),
        ),
        TreeRowKind::ToolResult => (
            role_label(strings::ROLE_RESULT),
            Style::default().fg(theme.success),
            if focused {
                strong
            } else {
                Style::default().fg(theme.text_muted)
            },
        ),
        TreeRowKind::SubtaskReport => (
            role_label(strings::ROLE_TASK),
            Style::default().fg(theme.accent_secondary),
            if focused {
                strong
            } else {
                Style::default().fg(theme.text_muted)
            },
        ),
        TreeRowKind::Compaction => (
            role_label(strings::ROLE_COMPACTION),
            Style::default().fg(theme.warning),
            Style::default().fg(theme.text_muted),
        ),
        TreeRowKind::TurnBoundary => (
            role_label(strings::ROLE_TURN),
            Style::default().fg(theme.text_faint),
            Style::default().fg(theme.text_faint),
        ),
    }
}

fn role_label(key: &str) -> String {
    let label = tr(key);
    let width = display_width(&label);
    if width >= 7 {
        truncate_ellipsis(&label, 7)
    } else {
        format!("{label}{}", " ".repeat(7 - width))
    }
}

fn format_hh_mm(timestamp_ms: i64) -> String {
    if timestamp_ms < 0 {
        return "--:--".to_owned();
    }
    let total_secs = timestamp_ms / 1000;
    let secs_in_day = total_secs.rem_euclid(86_400);
    format!("{:02}:{:02}", secs_in_day / 3600, (secs_in_day % 3600) / 60)
}
