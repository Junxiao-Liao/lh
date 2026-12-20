use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{
    row_render::{build_preview_lines, render_tree_row, tree_key_lines},
    state::TreeState,
    strings,
    types::{RewindAction, TreeFilterMode},
};
use crate::{
    theme::Theme,
    ui::viewport::{
        LineWindow, ViewportHit, draw_line_window, draw_line_window_mapped, line_window_bounds,
    },
    ui::{
        HitMap, HitTarget, KeyHint, OverlayInputMetrics, PanelSpec, PanelTone, ScreenFrame,
        ScreenRenderMetrics, ScrollZone, ScrollbarZone, display_width, glyphs,
        register_action_bar_keys, render_action_bar_with_hits, render_chip_group_with_hits,
        render_input_line, render_screen_with_metrics_hits, render_section_box,
        title_row_right_start, tr, tr_replace, truncate_ellipsis,
    },
};

pub struct TreeOverlayRender {
    pub input: Option<OverlayInputMetrics>,
    pub screen: ScreenRenderMetrics,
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
    let metrics = render_screen_with_metrics_hits(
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
        hit_map,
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
    hit_map.push_selection_region(search_inner);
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
                        tr_replace(strings::ACTIVE_FILTER, &[("%{query}", &query)])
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
        let message = tr_replace(strings::UNAVAILABLE_BANNER, &[("{reason}", reason)]);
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
        hit_map.push_selection_region(preview_inner);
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
        hints.push(("f", tr(strings::HINT_FORK)));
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
    hit_map.push_selection_region(inner);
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
