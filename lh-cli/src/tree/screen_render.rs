use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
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
    ui::viewport::{LineWindowMappedSpec, LineWindowView, ViewportHit, draw_line_window_mapped},
    ui::{
        HitMap, HitTarget, PanelSpec, PanelTone, ScreenWithInput, ScrollZone, ScrollbarZone,
        draw_empty_screen_with_chips, draw_search_field, glyphs, render_chip_group_with_hits,
        render_section_box, split_top, strings::NO_MATCH, title_row_right_start, tr,
    },
};

const SEARCH_HEIGHT: u16 = 3;
const MIN_HEIGHT_WITH_PREVIEW: u16 = 12;
const MAX_PREVIEW_HEIGHT: u16 = 7;

pub fn draw_tree_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TreeState,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) -> ScreenWithInput {
    let width = area.width as usize;
    let filter_labels: Vec<String> = TreeFilterMode::ALL
        .iter()
        .map(|mode| tr(filter_key(*mode)))
        .collect();
    let filter_refs: Vec<&str> = filter_labels.iter().map(String::as_str).collect();
    let chips =
        render_chip_group_with_hits("", &filter_refs, state.filter.index(), Some("tab"), theme);
    let metrics = draw_empty_screen_with_chips(
        frame,
        area,
        (&[&tr(strings::CRUMB)], chips.spans.clone()),
        &key_hints(state),
        theme,
        hit_map,
    );
    register_filter_hits(area, metrics.title_row_y, &chips, width, theme, hit_map);

    let (search_area, rest) = split_top(metrics.body_area, SEARCH_HEIGHT);
    let input = draw_search_field(frame, search_area, &state.search_editor, theme, hit_map);
    let preview_height = if state.rows.is_empty() || rest.height < MIN_HEIGHT_WITH_PREVIEW {
        0
    } else {
        (rest.height / 3).min(MAX_PREVIEW_HEIGHT)
    };
    let (list_area, preview_area) = split_top(rest, rest.height - preview_height);
    draw_tree_list(frame, list_area, state, theme, hit_map, dragging);
    if preview_height > 0 {
        let lines = build_preview_lines(state, preview_area.width as usize, theme);
        draw_tree_preview(frame, preview_area, lines, theme, hit_map);
    }
    ScreenWithInput {
        input,
        screen: metrics,
    }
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
            title: None,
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

fn key_hints(state: &TreeState) -> Vec<(&'static str, String)> {
    let esc_label = tr(if state.search_editor.is_empty() {
        strings::HINT_CLOSE
    } else {
        strings::HINT_CLEAR
    });
    let enter_label = match state.selected_node().map(|node| &node.rewind) {
        Some(RewindAction::EditUser { .. }) => Some(strings::HINT_EDIT_AGAIN),
        Some(RewindAction::RewindTo(_)) => Some(strings::HINT_CONTINUE),
        Some(RewindAction::Unavailable(_)) | None => None,
    };
    [
        ("↑↓", tr(strings::HINT_CHOOSE)),
        ("←→", tr(strings::HINT_FOLD)),
    ]
    .into_iter()
    .chain(enter_label.map(|label| ("enter", tr(label))))
    .chain([("esc", esc_label)])
    .collect()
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
    let follow_line = state.scroll_offset.is_none().then_some(state.selected);
    let (inner, _) = render_section_box(
        frame,
        area,
        &PanelSpec {
            title: None,
            badge: None,
            focused: false,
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
            tr(NO_MATCH)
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
