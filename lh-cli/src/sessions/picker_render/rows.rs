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
        HitMap, HitTarget, PanelSpec, PanelTone, ScrollZone, ScrollbarZone, fill_focused_row,
        filled_style, glyphs, render_section_box, truncate_ellipsis,
        viewport::{LineWindow, LineWindowView, ViewportHit, draw_line_window},
    },
};

const COLUMN_GAP: &str = "  ";
const AGE_WIDTH: usize = 21;
const MIN_WIDTH_WITH_AGE: usize = 48;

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

fn shows_age(width: usize) -> bool {
    width >= MIN_WIDTH_WITH_AGE
}

fn title_width(width: usize) -> usize {
    let columns_width = if shows_age(width) {
        AGE_WIDTH + display_width(&tr(strings::OPEN_BADGE)) + 2 * COLUMN_GAP.len()
    } else {
        0
    };
    width.saturating_sub(display_width(glyphs::FOCUS_GUTTER) + columns_width)
}

pub(super) fn text_the_row_cannot_show(listing: &SessionListing, width: usize) -> String {
    let title = listing_title(listing);
    let is_cut = display_width(&title) > title_width(width);
    let id = listing.id.as_str().to_owned();
    let id_and_age = if shows_age(width) {
        id
    } else {
        id + COLUMN_GAP + &age_and_size(listing)
    };
    [id_and_age]
        .into_iter()
        .chain(is_cut.then_some(title))
        .chain(listing_preview(listing))
        .collect::<Vec<_>>()
        .join("\n")
}

fn session_row(
    listing: &SessionListing,
    open: bool,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let open_badge = tr(strings::OPEN_BADGE);
    let muted = Style::default().fg(theme.text_muted);
    let mut spans = vec![
        focus_mark(focused, theme),
        Span::styled(
            fit_column(&listing_title(listing), title_width(width)),
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    if shows_age(width) {
        spans.push(Span::raw(COLUMN_GAP));
        spans.push(Span::styled(
            fit_column(&age_and_size(listing), AGE_WIDTH),
            muted,
        ));
        spans.push(Span::raw(COLUMN_GAP));
        spans.push(if open {
            Span::styled(open_badge, filled_style(theme))
        } else {
            Span::raw(" ".repeat(display_width(&open_badge)))
        });
    }
    if focused {
        spans = fill_focused_row(spans, width, theme);
    }
    Line::from(spans)
}

fn focus_mark(focused: bool, theme: &Theme) -> Span<'static> {
    if focused {
        Span::styled(
            glyphs::FOCUS_GUTTER,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::raw(glyphs::EMPTY_GUTTER)
    }
}

fn fit_column(text: &str, width: usize) -> String {
    let fitted = truncate_ellipsis(text, width);
    let padding = " ".repeat(width.saturating_sub(display_width(&fitted)));
    fitted + &padding
}

fn age_and_size(listing: &SessionListing) -> String {
    tr_replace(
        strings::ROW_METADATA,
        &[
            ("%{age}", relative_age(listing.updated_at.0)),
            ("%{count}", listing.message_count.to_string()),
        ],
    )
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
