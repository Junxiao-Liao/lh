use lh_core::api::session::SessionListing;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{tr, tr_replace};
use crate::{
    sessions::{
        picker::{SessionPicker, listing_preview, listing_title},
        strings,
    },
    theme::Theme,
    transcript::display_width,
    ui::{
        HitMap, HitTarget, PanelSpec, PanelTone, ScrollZone, ScrollbarZone, glyphs,
        render_section_box, truncate_ellipsis,
        viewport::{LineWindow, LineWindowView, ViewportHit, draw_line_window},
    },
};

pub(super) struct SessionListSpec<'a> {
    pub(super) picker: &'a SessionPicker,
    pub(super) active_id: &'a str,
    pub(super) dragging: bool,
}

pub(super) fn draw_session_list(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: &SessionListSpec<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    let SessionListSpec {
        picker,
        active_id,
        dragging,
    } = *spec;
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
    if picker.listings.is_empty() || picker.selection.is_empty() {
        let message = if picker.listings.is_empty() {
            tr(strings::EMPTY_WORKSPACE)
        } else {
            tr_replace(
                strings::EMPTY_FILTER,
                &[("%{filter}", picker.selection.filter().to_owned())],
            )
        };
        draw_empty(frame, inner, message, theme);
        hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
        return;
    }

    let window = build_session_window(picker, active_id, inner.width as usize, theme);
    draw_line_window(
        frame,
        inner,
        &window,
        LineWindowView {
            scroll: picker.scroll_offset,
            scroll_zone: ScrollZone::OverlayList,
            scrollbar_zone: ScrollbarZone::OverlayList,
            dragging,
        },
        hit_map,
        theme,
    );
}

fn build_session_window(
    picker: &SessionPicker,
    active_id: &str,
    width: usize,
    theme: &Theme,
) -> LineWindow {
    let mut lines = Vec::new();
    let mut hits = Vec::new();
    for (position, (listing_index, _)) in picker.selection.visible().iter().enumerate() {
        let focused = position == picker.selection.selected_position();
        let Some(listing) = picker.listings.get(*listing_index) else {
            continue;
        };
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
    window
}

fn draw_empty(frame: &mut Frame<'_>, area: Rect, text: String, theme: &Theme) {
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::raw(glyphs::EMPTY_GUTTER),
            Span::styled(text, Style::default().fg(theme.text_muted)),
        ])),
        area,
    );
}

fn session_row(
    listing: &SessionListing,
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
        used = push_row_metadata(&mut spans, listing, open, width, used, theme);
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

fn push_row_metadata(
    spans: &mut Vec<Span<'static>>,
    listing: &SessionListing,
    open: bool,
    width: usize,
    mut used: usize,
    theme: &Theme,
) -> usize {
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
    used + metadata_budget + usize::from(open) * 7
}

pub(super) fn relative_age(timestamp_ms: i64) -> String {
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
