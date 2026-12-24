use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{
    row_render::{build_preview_lines, render_tree_row},
    state::TreeState,
    strings,
    types::{RewindAction, TreeFilterMode},
};
use crate::{
    theme::Theme,
    ui::viewport::{
        LineWindowMappedSpec, LineWindowView, ViewportHit, draw_line_window_mapped,
        line_window_bounds,
    },
    ui::{
        HitMap, HitTarget, KeyHint, OverlayInputMetrics, PanelSpec, PanelTone, ScreenFrame,
        ScreenRenderMetrics, ScrollZone, ScrollbarZone, display_width, glyphs,
        register_action_bar_keys, render_action_bar_with_hits, render_chip_group_with_hits,
        render_input_line, render_screen_with_metrics_hits, render_section_box,
        title_row_right_start, tr, tr_replace, wrap_line,
    },
};

pub struct TreeOverlayRender {
    pub input: Option<OverlayInputMetrics>,
    pub screen: ScreenRenderMetrics,
}

pub fn draw_tree_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TreeState,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) -> TreeOverlayRender {
    let width = area.width as usize;
    let query = state.search_editor.text();
    let filter_labels: Vec<String> = TreeFilterMode::ALL
        .iter()
        .map(|mode| tr(filter_key(*mode)))
        .collect();
    let filter_refs: Vec<&str> = filter_labels.iter().map(String::as_str).collect();
    let chips =
        render_chip_group_with_hits("", &filter_refs, state.filter.index(), Some("tab"), theme);
    let hint_pairs = tree_hint_pairs(state);
    let hints: Vec<KeyHint<'_>> = hint_pairs
        .iter()
        .map(|(key, label)| KeyHint {
            key,
            label: label.as_str(),
        })
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, width, theme);
    let metrics = render_screen_with_metrics_hits(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &[&tr(strings::CRUMB)],
            right_chips: chips.spans.clone(),
            body: Vec::new(),
            callout: None,
            bottom_line: action_bar.line.clone(),
            scroll: 0,
        },
        theme,
        hit_map,
    );

    register_filter_hits(area, metrics.title_row_y, &chips, width, theme, hit_map);
    register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);

    let body = metrics.body_area;
    if body.width == 0 || body.height == 0 {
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
    let input = draw_tree_search_box(frame, search_area, state, &query, theme, hit_map);

    let mut remaining_y = body.y.saturating_add(search_area.height);
    let mut remaining_height = body.height.saturating_sub(search_area.height);
    if remaining_height == 0 {
        return TreeOverlayRender {
            input,
            screen: metrics,
        };
    }

    let banner_height = draw_unavailable_banner(
        frame,
        Rect::new(body.x, remaining_y, body.width, remaining_height),
        state,
        theme,
    );
    remaining_y = remaining_y.saturating_add(banner_height);
    remaining_height = remaining_height.saturating_sub(banner_height);
    if remaining_height == 0 {
        return TreeOverlayRender {
            input,
            screen: metrics,
        };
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
    draw_tree_list(
        frame,
        Rect::new(body.x, remaining_y, body.width, list_height),
        state,
        theme,
        hit_map,
        dragging,
    );
    remaining_y = remaining_y.saturating_add(list_height);

    if preview_height >= 4 && remaining_y < body.y + body.height {
        let preview_area = Rect::new(body.x, remaining_y, body.width, preview_height);
        draw_tree_preview(frame, preview_area, preview_lines, theme, hit_map);
    }

    TreeOverlayRender {
        input,
        screen: metrics,
    }
}

fn draw_tree_search_box(
    frame: &mut Frame<'_>,
    search_area: Rect,
    state: &TreeState,
    query: &str,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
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
    hit_map.push_selection_region(search_inner);
    if search_inner.height == 0 || search_inner.width == 0 {
        return None;
    }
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
                    tr_replace(strings::ACTIVE_FILTER, &[("%{query}", query)])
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
}

fn draw_unavailable_banner(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TreeState,
    theme: &Theme,
) -> u16 {
    let Some(reason) = state.selected_node().and_then(|node| match &node.rewind {
        RewindAction::Unavailable(reason) => Some(tr(reason)),
        _ => None,
    }) else {
        return 0;
    };
    let message = tr_replace(
        strings::UNAVAILABLE_BANNER,
        &[("{reason}", reason.as_str())],
    );
    let wrapped = wrap_line(&message, area.width.saturating_sub(2).max(1) as usize);
    let banner_height = (wrapped.len() as u16).min(2).min(area.height);
    let banner_lines: Vec<Line<'static>> = wrapped
        .into_iter()
        .take(banner_height as usize)
        .enumerate()
        .map(|(index, segment)| {
            let prefix = if index == 0 {
                Span::styled(
                    format!("{} ", glyphs::WARN),
                    Style::default().fg(theme.warning),
                )
            } else {
                Span::raw("  ")
            };
            Line::from(vec![
                prefix,
                Span::styled(segment, Style::default().fg(theme.warning)),
            ])
        })
        .collect();
    frame.render_widget(
        Paragraph::new(banner_lines),
        Rect::new(area.x, area.y, area.width, banner_height),
    );
    banner_height
}

fn draw_tree_preview(
    frame: &mut Frame<'_>,
    preview_area: Rect,
    preview_lines: Vec<Line<'static>>,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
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
    hit_map.push_selection_region(preview_inner);
    let visible: Vec<Line<'static>> = preview_lines
        .into_iter()
        .take(preview_inner.height as usize)
        .collect();
    frame.render_widget(Paragraph::new(visible), preview_inner);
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
    if state.search_active {
        return vec![
            ("enter", tr(strings::HINT_APPLY)),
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
    frame: &mut Frame<'_>,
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
        let start_s = (offset + 1).to_string();
        let end_s = end.max(offset + 1).to_string();
        let total_s = total.to_string();
        tr_replace(
            strings::SHOWING,
            &[
                ("%{start}", &start_s),
                ("%{end}", &end_s),
                ("%{total}", &total_s),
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
    hit_map.push_selection_region(inner);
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
        LineWindowMappedSpec {
            total_lines: total,
            follow_line,
            view: LineWindowView {
                scroll: state.scroll_offset,
                scroll_zone: ScrollZone::OverlayList,
                scrollbar_zone: ScrollbarZone::OverlayList,
                dragging,
            },
        },
        hit_map,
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
