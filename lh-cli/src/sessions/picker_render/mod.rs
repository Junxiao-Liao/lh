mod rows;

use lh_core::api::session::SessionListing;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use self::rows::{SessionListSpec, draw_session_list, text_the_row_cannot_show};
use crate::{
    sessions::{picker::SessionPicker, strings},
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::{
        HitMap, HitTarget, KeyHint, OverlayInputMetrics, PanelSpec, PanelTone, ScreenFrame,
        ScreenRenderMetrics, register_action_bar_keys, render_action_bar_with_hits,
        render_input_line, render_screen_with_metrics_hits, render_section_box,
    },
};

const BORDERS: u16 = 2;
const MIN_HEIGHT_WITH_DETAILS: u16 = 8;
const MAX_DETAIL_LINES: usize = 3;

pub struct SessionPickerOverlayRender {
    pub input: Option<OverlayInputMetrics>,
    pub screen: ScreenRenderMetrics,
}

pub(super) fn tr(key: &str) -> String {
    t!(key).to_string()
}

pub(super) fn tr_replace(key: &str, replacements: &[(&str, String)]) -> String {
    let mut text = tr(key);
    for (token, value) in replacements {
        text = text.replace(token, value);
    }
    text
}

pub struct SessionPickerDrawSpec<'a> {
    pub picker: &'a SessionPicker,
    pub active_id: &'a str,
    pub dragging: bool,
}

pub fn draw_session_picker_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: &SessionPickerDrawSpec<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> SessionPickerOverlayRender {
    let SessionPickerDrawSpec {
        picker,
        active_id,
        dragging,
    } = *spec;
    let width = area.width as usize;
    let mut hint_pairs = Vec::new();
    if !picker.selection.is_empty() {
        hint_pairs.push(("enter", tr(strings::HINT_OPEN)));
    }
    hint_pairs.push(("esc", tr(strings::HINT_CLOSE)));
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
    let detail_height = if remaining_height < MIN_HEIGHT_WITH_DETAILS || picker.selection.is_empty()
    {
        0
    } else {
        BORDERS + most_detail_lines(picker, body.width)
    };
    let list_height = remaining_height.saturating_sub(detail_height);
    draw_session_list(
        frame,
        Rect::new(body.x, list_y, body.width, list_height),
        &SessionListSpec {
            picker,
            active_id,
            dragging,
        },
        theme,
        hit_map,
    );
    if detail_height > 0 {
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
        let rendered: Vec<Line<'static>> = picker
            .selected()
            .map_or_default(|listing| detail_lines(listing, body.width))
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

fn most_detail_lines(picker: &SessionPicker, body_width: u16) -> u16 {
    picker
        .selection
        .visible()
        .iter()
        .filter_map(|(index, _)| picker.listings.get(*index))
        .map(|listing| detail_lines(listing, body_width).len())
        .max()
        .unwrap_or(0) as u16
}

fn detail_lines(listing: &SessionListing, body_width: u16) -> Vec<String> {
    let inner_width = body_width.saturating_sub(BORDERS);
    let text = text_the_row_cannot_show(listing, inner_width as usize);
    wrap_line(&text, inner_width.saturating_sub(2).max(1) as usize)
        .into_iter()
        .take(MAX_DETAIL_LINES)
        .collect()
}

fn draw_search(
    frame: &mut Frame<'_>,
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
