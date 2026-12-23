use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::{
    picker::{SessionPicker, listing_preview, listing_title},
    strings,
};
use crate::{
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::viewport::{LineWindow, ViewportHit, draw_line_window},
    ui::{
        HitMap, HitTarget, KeyHint, OverlayInputMetrics, PanelSpec, PanelTone, ScreenFrame,
        ScreenRenderMetrics, ScrollZone, ScrollbarZone, glyphs, register_action_bar_keys,
        render_action_bar_with_hits, render_input_line, render_screen_with_metrics_hits,
        render_section_box, truncate_ellipsis,
    },
};

pub struct SessionPickerOverlayRender {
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

pub fn draw_session_picker_screen(
    frame: &mut Frame,
    area: Rect,
    picker: &SessionPicker,
    active_id: &str,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) -> SessionPickerOverlayRender {
    let width = area.width as usize;
    let mut hint_pairs = Vec::new();
    if !picker.selection.is_empty() {
        hint_pairs.push(("enter", tr(strings::HINT_OPEN)));
    }
    hint_pairs.push(("esc", tr(strings::HINT_CLOSE)));
    let hints: Vec<KeyHint> = hint_pairs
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
            right_chips: Vec::new(),
            body: Vec::new(),
            callout: None,
            bottom_line: action_bar.line.clone(),
            scroll: 0,
        },
        theme,
        hit_map,
    );
    register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);

    let body = metrics.body_area;
    if body.width < 12 || body.height < 5 {
        return SessionPickerOverlayRender {
            input: None,
            screen: metrics,
        };
    }
    let search_area = Rect::new(body.x, body.y, body.width, 3.min(body.height));
    let input = draw_search(frame, search_area, picker, theme, hit_map);
    let list_y = body.y.saturating_add(search_area.height);
    let remaining_height = body.height.saturating_sub(search_area.height);
    let selected_detail = picker.selected().map(|listing| {
        let title = listing_title(listing);
        let metadata = tr_replace(
            strings::ROW_METADATA,
            &[
                ("%{age}", relative_age(listing.updated_at.0)),
                ("%{count}", listing.message_count.to_string()),
            ],
        );
        let mut text = format!("{title}  {}  {metadata}", listing.id.as_str());
        if let Some(preview) = listing_preview(listing)
            && !preview.trim().is_empty()
        {
            text.push('\n');
            text.push_str(preview.trim());
        }
        text
    });
    let detail_lines: Vec<String> = if remaining_height >= 8 {
        selected_detail
            .as_deref()
            .map(|text| {
                wrap_line(text, body.width.saturating_sub(4).max(1) as usize)
                    .into_iter()
                    .take(3)
                    .collect()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let detail_height = if detail_lines.is_empty() {
        0
    } else {
        (detail_lines.len() as u16 + 2).min(remaining_height.saturating_sub(3))
    };
    let list_height = remaining_height.saturating_sub(detail_height);
    draw_session_list(
        frame,
        Rect::new(body.x, list_y, body.width, list_height),
        picker,
        active_id,
        theme,
        hit_map,
        dragging,
    );
    if detail_height >= 3 {
        let detail_area = Rect::new(
            body.x,
            list_y.saturating_add(list_height),
            body.width,
            detail_height,
        );
        let (inner, _) = render_section_box(
            frame,
            detail_area,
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
        let rendered: Vec<Line<'static>> = detail_lines
            .into_iter()
            .take(inner.height as usize)
            .map(|line| Line::from(Span::styled(line, Style::default().fg(theme.text_muted))))
            .collect();
        frame.render_widget(Paragraph::new(rendered), inner);
    }
    SessionPickerOverlayRender {
        input,
        screen: metrics,
    }
}

fn draw_search(
    frame: &mut Frame,
    area: Rect,
    picker: &SessionPicker,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    let (inner, _) = render_section_box(
        frame,
        area,
        &PanelSpec {
            title: Some(&tr(strings::SEARCH_TITLE)),
            badge: None,
            focused: true,
            tone: PanelTone::Default,
            fill_bg: Some(theme.surface_raised),
        },
        false,
        theme,
    );
    hit_map.push_selection_region(inner);
    if inner.width == 0 || inner.height == 0 {
        return None;
    }
    let line = if picker.search_editor.text().is_empty() {
        empty_search_field(theme)
    } else {
        render_input_line(
            "/ ",
            None,
            &picker.search_editor,
            false,
            inner.width as usize,
            theme,
        )
    };
    frame.render_widget(Paragraph::new(line), inner);
    let input = OverlayInputMetrics {
        row: inner.y,
        start_col: inner.x,
        inner_width: inner.width as usize,
        prefix_cols: display_width("/ "),
        masked: false,
    };
    hit_map.push_target(
        Rect::new(inner.x, inner.y, inner.width, 1),
        HitTarget::InlineInput(input),
    );
    Some(input)
}

fn empty_search_field(theme: &Theme) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            "/ ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            " ",
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::REVERSED),
        ),
        Span::styled(
            tr(strings::SEARCH_PLACEHOLDER),
            Style::default().fg(theme.text_faint),
        ),
    ])
}

fn draw_session_list(
    frame: &mut Frame,
    area: Rect,
    picker: &SessionPicker,
    active_id: &str,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: bool,
) {
    if area.width < 8 || area.height < 3 {
        return;
    }
    let total = picker.selection.len();
    let viewport = area.height.saturating_sub(2) as usize;
    let max_offset = total.saturating_sub(viewport);
    let offset = picker
        .scroll_offset
        .unwrap_or_else(|| {
            picker
                .selection
                .selected_position()
                .saturating_sub(viewport / 2)
                .min(max_offset)
        })
        .min(max_offset);
    let end = (offset + viewport).min(total);
    let badge = if total == 0 {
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
    let (inner, _) = render_section_box(
        frame,
        area,
        &PanelSpec {
            title: Some(&tr(strings::LIST_TITLE)),
            badge: if badge.is_empty() { None } else { Some(&badge) },
            focused: true,
            tone: PanelTone::Default,
            fill_bg: Some(theme.surface_raised),
        },
        false,
        theme,
    );
    hit_map.push_selection_region(inner);
    if picker.listings.is_empty() {
        draw_empty(frame, inner, tr(strings::EMPTY_WORKSPACE), theme);
        hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
        return;
    }
    if picker.selection.is_empty() {
        draw_empty(
            frame,
            inner,
            tr_replace(
                strings::EMPTY_FILTER,
                &[("%{filter}", picker.selection.filter().to_owned())],
            ),
            theme,
        );
        hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
        return;
    }

    let visible = picker.selection.visible();
    let width = inner.width as usize;
    let mut lines = Vec::new();
    let mut hits = Vec::new();
    for (position, (listing_index, _)) in visible.iter().enumerate() {
        let focused = position == picker.selection.selected_position();
        let listing = &picker.listings[*listing_index];
        let open = active_id == listing.id.as_str();
        lines.push(session_row(listing, open, focused, width, theme));
        hits.push(ViewportHit {
            line: position,
            start_col: 0,
            end_col: width,
            target: HitTarget::SessionRow(position),
        });
    }
    let mut window = LineWindow::new(lines);
    window.hits = hits;
    window.follow_line = picker
        .scroll_offset
        .is_none()
        .then_some(picker.selection.selected_position());
    draw_line_window(
        frame,
        inner,
        &window,
        picker.scroll_offset,
        ScrollZone::OverlayList,
        ScrollbarZone::OverlayList,
        hit_map,
        dragging,
        theme,
    );
}

fn draw_empty(frame: &mut Frame, area: Rect, text: String, theme: &Theme) {
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::raw(glyphs::EMPTY_GUTTER),
            Span::styled(text, Style::default().fg(theme.text_muted)),
        ])),
        area,
    );
}

fn session_row(
    listing: &lh_core::api::session::SessionListing,
    open: bool,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let title = listing_title(listing);
    let preview = listing_preview(listing).unwrap_or_default();
    let id = listing.id.as_str();
    let mut spans = Vec::new();
    spans.push(Span::styled(
        if focused {
            glyphs::FOCUS_GUTTER
        } else {
            glyphs::EMPTY_GUTTER
        },
        if focused {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        },
    ));
    let available = width.saturating_sub(2);
    let title_budget = if width < 44 {
        available
    } else {
        (available / 3).clamp(14, 28)
    };
    let title_text = truncate_ellipsis(&title, title_budget);
    let title_width = display_width(&title_text);
    spans.push(Span::styled(
        title_text,
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::BOLD),
    ));
    if width >= 44 && title_width < title_budget {
        spans.push(Span::raw(" ".repeat(title_budget - title_width)));
    }
    let mut used = 2 + if width >= 44 {
        title_budget
    } else {
        title_width
    };
    if width >= 34 && used + 2 < width {
        spans.push(Span::raw("  "));
        used += 2;
        let id_budget = if width < 58 { 8 } else { 12 };
        let id_text = truncate_ellipsis(id, id_budget);
        let id_width = display_width(&id_text);
        spans.push(Span::styled(id_text, Style::default().fg(theme.text_muted)));
        if id_width < id_budget {
            spans.push(Span::raw(" ".repeat(id_budget - id_width)));
        }
        used += id_budget;
    }
    if width >= 44 && used + 2 < width {
        spans.push(Span::raw("  "));
        used += 2;
        let metadata = tr_replace(
            strings::ROW_METADATA,
            &[
                ("%{age}", relative_age(listing.updated_at.0)),
                ("%{count}", listing.message_count.to_string()),
            ],
        );
        if open {
            spans.push(Span::styled(
                tr(strings::OPEN_BADGE),
                Style::default()
                    .fg(theme.pill_active_fg)
                    .bg(theme.pill_active_bg)
                    .add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::raw(" "));
        }
        let metadata_budget = if width < 72 { 16 } else { 24 };
        let metadata_text = truncate_ellipsis(&metadata, metadata_budget);
        let metadata_width = display_width(&metadata_text);
        spans.push(Span::styled(
            metadata_text,
            Style::default().fg(theme.text_muted),
        ));
        if metadata_width < metadata_budget {
            spans.push(Span::raw(" ".repeat(metadata_budget - metadata_width)));
        }
        used += metadata_budget + usize::from(open) * 7;
    }
    if width >= 58 && used + 2 < width {
        spans.push(Span::raw("  "));
        used += 2;
        let preview_budget = width.saturating_sub(used + 1);
        let preview_text = truncate_ellipsis(&preview, preview_budget);
        spans.push(Span::styled(
            preview_text,
            Style::default().fg(theme.text_faint),
        ));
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
    Line::from(spans)
}

fn relative_age(timestamp_ms: i64) -> String {
    let elapsed = crate::engine::now_ms()
        .0
        .saturating_sub(timestamp_ms)
        .max(0);
    if elapsed < 60_000 {
        tr(strings::AGE_NOW)
    } else if elapsed < 3_600_000 {
        tr_replace(
            strings::AGE_MINUTES,
            &[("%{count}", (elapsed / 60_000).to_string())],
        )
    } else if elapsed < 86_400_000 {
        tr_replace(
            strings::AGE_HOURS,
            &[("%{count}", (elapsed / 3_600_000).to_string())],
        )
    } else {
        tr_replace(
            strings::AGE_DAYS,
            &[("%{count}", (elapsed / 86_400_000).to_string())],
        )
    }
}
