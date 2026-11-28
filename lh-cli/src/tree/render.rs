use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    state::TreeState,
    types::{FlatTreeRow, RewindAction, TreeFilterMode, TreeNode, TreeRowKind},
};
use crate::{
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::{
        Callout, CalloutTone, KeyHint, ScreenFrame, glyphs, render_action_bar, render_callout,
        render_chip_group, render_screen, truncate_ellipsis,
    },
};

const MAX_PREVIEW_LINES: usize = 3;

pub fn render_tree(frame: &mut Frame, area: Rect, state: &TreeState, theme: &Theme) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let width = area.width as usize;
    let query = state.search_editor.text();
    let search_crumb = if state.search_active || !query.is_empty() {
        Some(format!("tree · /{query} ({})", state.rows.len()))
    } else {
        None
    };
    let breadcrumbs: [&str; 1] = [search_crumb.as_deref().unwrap_or("tree")];

    let filter_labels: Vec<&str> = TreeFilterMode::ALL
        .iter()
        .map(|mode| mode.label())
        .collect();
    let right_chips = render_chip_group(
        "",
        &filter_labels,
        state.filter.index(),
        Some("tab"),
        theme,
    );

    let callout = build_callout(state);
    let callout_height = callout
        .as_ref()
        .map(|item| render_callout(item, width, theme).len())
        .unwrap_or(0);
    let callout_reserved = if callout_height > 0 {
        callout_height + 1
    } else {
        0
    };

    let preview_lines = build_preview_lines(state, width, theme);
    let preview_reserved = if preview_lines.is_empty() {
        0
    } else {
        preview_lines.len() + 1
    };

    let middle_budget = (area.height as usize).saturating_sub(4);
    let list_budget = middle_budget
        .saturating_sub(callout_reserved + preview_reserved)
        .max(1);

    let mut body = Vec::new();
    if state.rows.is_empty() {
        let empty_text = if state.nodes.is_empty() {
            "No conversation entries yet."
        } else {
            "No entries match the current filter or search."
        };
        body.push(Line::from(Span::styled(
            format!("{}{empty_text}", glyphs::EMPTY_GUTTER),
            Style::default().fg(theme.text_muted),
        )));
    } else {
        let (start, end) = window_range(state.rows.len(), state.selected, list_budget);
        for (pos, row) in state.rows[start..end].iter().enumerate() {
            let row_index = start + pos;
            let focused = row_index == state.selected;
            let node = &state.nodes[row.node_index];
            body.push(render_tree_row(row, node, focused, width, theme));
        }
    }

    if !preview_lines.is_empty() && middle_budget > preview_reserved + callout_reserved {
        body.push(Line::default());
        body.extend(preview_lines);
    }

    let hints = [
        KeyHint {
            key: "enter",
            label: "rewind",
        },
        KeyHint {
            key: "tab",
            label: "filter",
        },
        KeyHint {
            key: "/",
            label: "search",
        },
        KeyHint {
            key: "esc",
            label: "close",
        },
    ];
    let bottom_line = render_action_bar(&hints, true, width, theme);

    render_screen(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &breadcrumbs,
            right_chips,
            body,
            callout,
            bottom_line,
            scroll: 0,
        },
        theme,
    );
}

fn build_callout(state: &TreeState) -> Option<Callout<'static>> {
    let node = state.selected_node()?;
    match &node.rewind {
        RewindAction::EditUser { .. } => Some(Callout {
            tone: CalloutTone::Info,
            title: None,
            body: "Rewind here: lh moves back before this message and pre-fills its text in the composer so you can edit and resend. The current branch stays in the tree.",
        }),
        RewindAction::RewindTo(_) => Some(Callout {
            tone: CalloutTone::Info,
            title: None,
            body: "Rewind here: lh continues after this entry. The current branch stays in the tree.",
        }),
        RewindAction::Unavailable(reason) => Some(Callout {
            tone: CalloutTone::Warning,
            title: None,
            body: reason,
        }),
    }
}

fn build_preview_lines(state: &TreeState, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let Some(node) = state.selected_node() else {
        return Vec::new();
    };
    let text = node.preview.trim();
    if text.is_empty() {
        return Vec::new();
    }
    let wrap_width = width.saturating_sub(4).max(16);
    let wrapped = wrap_line(text, wrap_width);
    let clipped = wrapped.len() > MAX_PREVIEW_LINES;
    let mut lines = Vec::new();

    for (idx, mut segment) in wrapped.into_iter().take(MAX_PREVIEW_LINES).enumerate() {
        if clipped && idx + 1 == MAX_PREVIEW_LINES {
            segment = truncate_ellipsis(&format!("{segment}{}", glyphs::ELLIPSIS), wrap_width);
        }
        lines.push(Line::from(vec![
            Span::styled(glyphs::EMPTY_GUTTER, Style::default()),
            Span::styled(glyphs::CONTENT_GUTTER, Style::default().fg(theme.text_faint)),
            Span::styled(segment, Style::default().fg(theme.text_muted)),
        ]));
    }
    lines
}

fn render_tree_row(
    row: &FlatTreeRow,
    node: &TreeNode,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    if width == 0 {
        return Line::default();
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

    if row.foldable {
        let fold_glyph = if row.folded {
            glyphs::COLLAPSED
        } else {
            glyphs::EXPANDED
        };
        let fold_style = if focused {
            Style::default().fg(theme.text_muted)
        } else {
            Style::default().fg(theme.text_faint)
        };
        spans.push(Span::styled(fold_glyph, fold_style));
        used += display_width(fold_glyph);
    }

    if row.on_active_path {
        spans.push(Span::styled(
            glyphs::ACTIVE_PATH,
            Style::default().fg(theme.accent),
        ));
    } else {
        spans.push(Span::raw(glyphs::EMPTY_GUTTER));
    }
    used += display_width(glyphs::ACTIVE_PATH);

    let time_text = format_hh_mm(node.timestamp_ms);
    let mut right_spans = Vec::new();
    let mut right_width = 0usize;
    if row.is_active_leaf {
        right_spans.push(Span::styled("here", Style::default().fg(theme.accent)));
        right_spans.push(Span::raw("    "));
        right_width += display_width("here    ");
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
            glyphs::HAIRLINE,
        );
        let budget = body_limit.saturating_sub(used);
        let clipped = truncate_ellipsis(&marker, budget);
        used += display_width(&clipped);
        spans.push(Span::styled(clipped, Style::default().fg(theme.text_muted)));
    } else {
        let (tag_label, tag_style, text_style) = row_styles(node.kind, focused, theme);
        spans.push(Span::styled(tag_label, tag_style));
        used += display_width(tag_label);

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

    Line::from(spans)
}

fn row_styles(
    kind: TreeRowKind,
    focused: bool,
    theme: &Theme,
) -> (&'static str, Style, Style) {
    let strong = Style::default()
        .fg(theme.text_strong)
        .add_modifier(Modifier::BOLD);
    match kind {
        TreeRowKind::User => (
            "user   ",
            if focused {
                strong
            } else {
                Style::default().fg(theme.text_muted)
            },
            strong,
        ),
        TreeRowKind::Assistant => (
            "lh     ",
            if focused {
                strong
            } else {
                Style::default().fg(theme.text_muted)
            },
            if focused {
                strong
            } else {
                Style::default().fg(theme.text)
            },
        ),
        TreeRowKind::Tool => (
            "tool   ",
            Style::default().fg(theme.text_muted),
            if focused {
                strong
            } else {
                Style::default().fg(theme.text_muted)
            },
        ),
        TreeRowKind::Thinking => (
            "think  ",
            Style::default().fg(theme.text_faint),
            Style::default()
                .fg(theme.text_faint)
                .add_modifier(Modifier::ITALIC),
        ),
        TreeRowKind::ToolResult => (
            "result ",
            Style::default().fg(theme.text_faint),
            if focused {
                strong
            } else {
                Style::default().fg(theme.text_muted)
            },
        ),
        TreeRowKind::SubtaskReport => (
            "task   ",
            Style::default().fg(theme.text_muted),
            if focused {
                strong
            } else {
                Style::default().fg(theme.text_muted)
            },
        ),
        TreeRowKind::Compaction => (
            "compact",
            Style::default().fg(theme.text_muted),
            Style::default().fg(theme.text_muted),
        ),
        TreeRowKind::TurnBoundary => (
            "turn   ",
            Style::default().fg(theme.text_faint),
            Style::default().fg(theme.text_faint),
        ),
    }
}

fn window_range(total: usize, selected: usize, budget: usize) -> (usize, usize) {
    if total <= budget {
        return (0, total);
    }
    let half = budget / 2;
    let start = selected
        .saturating_sub(half)
        .min(total.saturating_sub(budget));
    let end = (start + budget).min(total);
    (start, end)
}

fn format_hh_mm(timestamp_ms: i64) -> String {
    if timestamp_ms < 0 {
        return "--:--".to_owned();
    }
    let total_secs = timestamp_ms / 1000;
    let secs_in_day = total_secs.rem_euclid(86_400);
    let hours = secs_in_day / 3600;
    let minutes = (secs_in_day % 3600) / 60;
    format!("{hours:02}:{minutes:02}")
}
