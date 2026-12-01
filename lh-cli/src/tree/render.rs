use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::{
    state::TreeState,
    strings,
    types::{FlatTreeRow, RewindAction, TreeFilterMode, TreeNode, TreeRowKind},
};
use crate::{
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::viewport::{
        LineWindow, ViewportHit, draw_line_window, draw_line_window_mapped, line_window_bounds,
    },
    ui::{
        HitMap, HitTarget, KeyHint, OverlayInputMetrics, PanelSpec, PanelTone, ScreenFrame,
        ScreenRenderMetrics, ScrollZone, ScrollbarZone, glyphs, register_action_bar_keys,
        render_action_bar_with_hits, render_chip_group_with_hits, render_input_line, render_screen_with_metrics,
        render_section_box, title_row_right_start, truncate_ellipsis,
    },
};

const MAX_PREVIEW_LINES: usize = 5;

pub struct TreeOverlayRender {
    pub input: Option<OverlayInputMetrics>,
    pub screen: ScreenRenderMetrics,
}

fn tr(key: &str) -> String {
    t!(key).to_string()
}

fn tr_replace(key: &str, replacements: &[(&str, String)]) -> String {
    let mut text = tr(key);
    for (token, value) in replacements {
        text = text.replace(token, value);
    }
    text
}

pub fn draw_tree_screen(
    frame: &mut Frame,
    area: Rect,
    state: &TreeState,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) -> TreeOverlayRender {
    let width = area.width as usize;
    let query = state.search_editor.text();
    let chips = (!state.show_keys).then(|| {
        let filter_labels: Vec<String> = TreeFilterMode::ALL
            .iter()
            .map(|mode| tr(filter_key(*mode)))
            .collect();
        let filter_refs: Vec<&str> = filter_labels.iter().map(String::as_str).collect();
        render_chip_group_with_hits("", &filter_refs, state.filter.index(), Some("tab"), theme)
    });
    let hint_pairs = tree_hint_pairs(state);
    let hints: Vec<KeyHint> = hint_pairs
        .iter()
        .map(|(key, label)| KeyHint {
            key,
            label: label.as_str(),
        })
        .collect();
    let show_keys_hint = !state.search_active && !state.show_keys;
    let action_bar = render_action_bar_with_hits(&hints, show_keys_hint, width, theme);
    let metrics = render_screen_with_metrics(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &[&tr(strings::CRUMB)],
            right_chips: chips
                .as_ref()
                .map_or_else(Vec::new, |chips| chips.spans.clone()),
            body: Vec::new(),
            callout: None,
            bottom_line: action_bar.line.clone(),
            scroll: 0,
        },
        theme,
    );

    if let Some(chips) = &chips {
        register_filter_hits(area, metrics.title_row_y, chips, width, theme, hit_map);
    }
    register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);

    let body = metrics.body_area;
    if body.width == 0 || body.height == 0 {
        return TreeOverlayRender {
            input: None,
            screen: metrics,
        };
    }
    if state.show_keys {
        draw_tree_keys(frame, body, state, theme, hit_map, dragging);
        return TreeOverlayRender {
            input: None,
            screen: metrics,
        };
    }
    if body.width < 12 || body.height < 4 {
        return TreeOverlayRender {
            input: None,
            screen: metrics,
        };
    }

    let search_area = Rect::new(body.x, body.y, body.width, 3.min(body.height));
    let (search_inner, _) = render_section_box(
        frame,
        search_area,
        &PanelSpec {
            title: Some(&tr(strings::SEARCH_TITLE)),
            badge: None,
            focused: state.search_active,
            tone: PanelTone::Default,
            fill_bg: Some(theme.surface_raised),
        },
        false,
        theme,
    );
    let input = if search_inner.height > 0 && search_inner.width > 0 {
        let input_width = search_inner.width as usize;
        let field = if state.search_active {
            render_input_line("/ ", None, &state.search_editor, false, input_width, theme)
        } else if query.is_empty() {
            Line::from(vec![
                Span::styled(
                    "/ ",
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    tr(strings::HINT_SEARCH),
                    Style::default().fg(theme.text_faint),
                ),
            ])
        } else {
            Line::from(vec![
                Span::styled(
                    "/ ",
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(
                        " {} ",
                        tr_replace(strings::ACTIVE_FILTER, &[("%{query}", query.clone())])
                    ),
                    Style::default()
                        .fg(theme.pill_active_fg)
                        .bg(theme.pill_active_bg)
                        .add_modifier(Modifier::BOLD),
                ),
            ])
        };
        frame.render_widget(Paragraph::new(field), search_inner);
        let input = OverlayInputMetrics {
            row: search_inner.y,
            start_col: search_inner.x,
            inner_width: input_width,
            prefix_cols: display_width("/ "),
            masked: false,
        };
        hit_map.push_target(
            Rect::new(search_inner.x, search_inner.y, search_inner.width, 1),
            HitTarget::InlineInput(input),
        );
        Some(input)
    } else {
        None
    };

    let mut remaining_y = body.y.saturating_add(search_area.height);
    let mut remaining_height = body.height.saturating_sub(search_area.height);
    if remaining_height == 0 {
        return TreeOverlayRender {
            input,
            screen: metrics,
        };
    }

    let unavailable_reason = state.selected_node().and_then(|node| match &node.rewind {
        RewindAction::Unavailable(reason) => Some(*reason),
        _ => None,
    });
    if let Some(reason) = unavailable_reason {
        let message = tr_replace(
            strings::UNAVAILABLE_BANNER,
            &[("{reason}", reason.to_owned())],
        );
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(glyphs::WARN, Style::default().fg(theme.warning)),
                Span::raw(" "),
                Span::styled(
                    truncate_ellipsis(&message, body.width.saturating_sub(2) as usize),
                    Style::default().fg(theme.warning),
                ),
            ])),
            Rect::new(body.x, remaining_y, body.width, 1),
        );
        remaining_y = remaining_y.saturating_add(1);
        remaining_height = remaining_height.saturating_sub(1);
        if remaining_height == 0 {
            return TreeOverlayRender {
                input,
                screen: metrics,
            };
        }
    }

    let preview_lines = build_preview_lines(state, body.width as usize, theme);
    let preview_candidate = (preview_lines.len() as u16 + 2)
        .min(7)
        .min(remaining_height / 3);
    let preview_height =
        if preview_lines.is_empty() || remaining_height < 10 || preview_candidate < 4 {
            0
        } else {
            preview_candidate
        };
    let list_height = remaining_height.saturating_sub(preview_height);
    let list_area = Rect::new(body.x, remaining_y, body.width, list_height);
    remaining_y = remaining_y.saturating_add(list_height);

    draw_tree_list(frame, list_area, state, theme, hit_map, dragging);

    if preview_height >= 4 && remaining_y < body.y + body.height {
        let preview_area = Rect::new(body.x, remaining_y, body.width, preview_height);
        let (preview_inner, _) = render_section_box(
            frame,
            preview_area,
            &PanelSpec {
                title: Some(&tr(strings::PREVIEW_TITLE)),
                badge: None,
                focused: false,
                tone: PanelTone::Default,
                fill_bg: Some(theme.surface_raised),
            },
            false,
            theme,
        );
        let visible: Vec<Line<'static>> = preview_lines
            .into_iter()
            .take(preview_inner.height as usize)
            .collect();
        frame.render_widget(Paragraph::new(visible), preview_inner);
    }

    TreeOverlayRender {
        input,
        screen: metrics,
    }
}

fn filter_key(mode: TreeFilterMode) -> &'static str {
    match mode {
        TreeFilterMode::Default => "tree.filter_default",
        TreeFilterMode::Messages => "tree.filter_messages",
        TreeFilterMode::User => "tree.filter_user",
        TreeFilterMode::All => "tree.filter_all",
    }
}

fn tree_hint_pairs(state: &TreeState) -> Vec<(&'static str, String)> {
    if state.show_keys {
        return vec![
            ("esc", tr(strings::HINT_BACK)),
            ("?", tr(strings::HINT_CLOSE)),
        ];
    }
    if state.search_active {
        return vec![
            ("enter", tr(strings::HINT_APPLY)),
            ("ctrl+u", tr(strings::HINT_CLEAR)),
            ("esc", tr(strings::HINT_CLEAR)),
        ];
    }
    let mut hints = Vec::new();
    if !state.rows.is_empty() {
        hints.push(("enter", tr(strings::HINT_REWIND)));
    }
    hints.push(("tab", tr(strings::HINT_FILTER)));
    hints.push(("/", tr(strings::HINT_SEARCH)));
    let esc_label = if state.search_editor.text().is_empty() {
        tr(strings::HINT_CLOSE)
    } else {
        tr(strings::HINT_CLEAR)
    };
    hints.push(("esc", esc_label));
    hints
}

fn register_filter_hits(
    area: Rect,
    row: u16,
    chips: &crate::ui::RenderedSegmented,
    width: usize,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    let left = crate::ui::build_breadcrumb_spans(&[&tr(strings::CRUMB)], theme);
    let Some(right_start) = title_row_right_start(&left, &chips.spans, width) else {
        return;
    };
    for (start, end, index) in &chips.ranges {
        hit_map.push_target(
            Rect::new(
                area.x.saturating_add((right_start + start) as u16),
                row,
                end.saturating_sub(*start) as u16,
                1,
            ),
            HitTarget::TreeFilter(*index),
        );
    }
}

fn draw_tree_list(
    frame: &mut Frame,
    area: Rect,
    state: &TreeState,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) {
    if area.height < 3 || area.width < 8 {
        return;
    }
    let total = state.rows.len();
    let viewport = area.height.saturating_sub(2) as usize;
    let follow_line = state.scroll_offset.is_none().then_some(state.selected);
    let (offset, end) = line_window_bounds(total, viewport, follow_line, state.scroll_offset);
    let showing = if total == 0 {
        String::new()
    } else {
        tr_replace(
            strings::SHOWING,
            &[
                ("%{start}", (offset + 1).to_string()),
                ("%{end}", end.max(offset + 1).to_string()),
                ("%{total}", total.to_string()),
            ],
        )
    };
    let title = tr(strings::LIST_TITLE);
    let (inner, _) = render_section_box(
        frame,
        area,
        &PanelSpec {
            title: Some(&title),
            badge: if showing.is_empty() {
                None
            } else {
                Some(&showing)
            },
            focused: !state.search_active,
            tone: PanelTone::Default,
            fill_bg: Some(theme.surface_raised),
        },
        false,
        theme,
    );
    if total == 0 {
        let text = if state.nodes.is_empty() {
            tr(strings::EMPTY_ENTRIES)
        } else {
            tr(strings::EMPTY_FILTERED)
        };
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::raw(glyphs::EMPTY_GUTTER),
                Span::styled(text, Style::default().fg(theme.text_muted)),
            ])),
            inner,
        );
        hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
        return;
    }

    let width = inner.width as usize;
    draw_line_window_mapped(
        frame,
        inner,
        total,
        follow_line,
        state.scroll_offset,
        ScrollZone::OverlayList,
        ScrollbarZone::OverlayList,
        hit_map,
        dragging,
        theme,
        |line_index| {
            let row = state.rows.get(line_index)?;
            let node = state.nodes.get(row.node_index)?;
            let rendered = render_tree_row(row, node, line_index == state.selected, width, theme);
            let mut hits = vec![ViewportHit {
                line: line_index,
                start_col: 0,
                end_col: width,
                target: HitTarget::TreeRow(line_index),
            }];
            if row.foldable {
                hits.push(ViewportHit {
                    line: line_index,
                    start_col: rendered.chevron_start,
                    end_col: rendered.chevron_end,
                    target: HitTarget::TreeFoldToggle(line_index),
                });
            }
            Some((rendered.line, hits))
        },
    );
}

fn draw_tree_keys(
    frame: &mut Frame,
    area: Rect,
    state: &TreeState,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let inner = if area.height >= 3 && area.width >= 8 {
        render_section_box(
            frame,
            area,
            &PanelSpec {
                title: Some(&tr(strings::KEYS_TITLE)),
                badge: None,
                focused: true,
                tone: PanelTone::Default,
                fill_bg: Some(theme.surface_raised),
            },
            false,
            theme,
        )
        .0
    } else {
        area
    };
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let window = LineWindow::new(tree_key_lines(inner.width as usize, theme));
    draw_line_window(
        frame,
        inner,
        &window,
        state.keys_scroll_offset,
        ScrollZone::OverlayList,
        ScrollbarZone::OverlayList,
        hit_map,
        dragging,
        theme,
    );
}

fn tree_key_lines(width: usize, theme: &Theme) -> Vec<Line<'static>> {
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

struct RenderedTreeRow {
    line: Line<'static>,
    chevron_start: usize,
    chevron_end: usize,
}

fn build_preview_lines(state: &TreeState, width: usize, theme: &Theme) -> Vec<Line<'static>> {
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

fn preview_line(segment: String, color: ratatui::style::Color, theme: &Theme) -> Line<'static> {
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

fn render_tree_row(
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
