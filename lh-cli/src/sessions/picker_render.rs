use lh_core::api::session::SessionListing;
use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use super::{
    picker::{SessionPicker, listing_name, text_beside_name},
    strings,
};
use crate::{
    theme::Theme,
    ui::{
        HitMap, HitTarget, PickListSpec, PickRow, ScreenWithInput, StatusBannerTone,
        draw_empty_screen, draw_pick_list, strings::NO_MATCH, tr,
    },
};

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
) -> ScreenWithInput {
    let picker = spec.picker;
    let close = ("esc", tr(strings::HINT_CLOSE));
    let hints = if picker.listings.is_empty() {
        vec![close]
    } else {
        vec![
            ("↑↓", tr(strings::HINT_CHOOSE)),
            ("enter", tr(strings::HINT_OPEN)),
            close,
        ]
    };
    let screen = draw_empty_screen(frame, area, &[&tr(strings::CRUMB)], &hints, theme, hit_map);
    let rows: Vec<PickRow> = picker
        .list
        .selection
        .visible()
        .iter()
        .filter_map(|(index, _)| picker.listings.get(*index))
        .enumerate()
        .map(|(position, listing)| {
            session_row(
                listing,
                listing.id.as_str() == spec.active_id,
                position,
                theme,
            )
        })
        .collect();
    let input = draw_pick_list(
        frame,
        screen.body_area,
        &PickListSpec {
            search: Some(&picker.list.search),
            rows: &rows,
            selected: Some(picker.list.selection.selected_position()),
            empty_text: &tr(if picker.listings.is_empty() {
                strings::EMPTY_WORKSPACE
            } else {
                NO_MATCH
            }),
            notice: picker
                .notice
                .as_deref()
                .map(|text| (text, StatusBannerTone::Error)),
            scroll: picker.list.scroll_offset,
            dragging: spec.dragging,
        },
        theme,
        hit_map,
    );
    ScreenWithInput { input, screen }
}

fn session_row(listing: &SessionListing, open: bool, position: usize, theme: &Theme) -> PickRow {
    let age = if open {
        tr(strings::OPEN_NOW)
    } else {
        relative_age(listing.updated_at.0)
    };
    PickRow {
        name: listing_name(listing),
        detail: if listing.problem.is_some() {
            age
        } else {
            t!(
                strings::ROW_METADATA,
                age = age,
                count = listing.message_count
            )
            .to_string()
        },
        detail_color: open.then_some(theme.success),
        about: [listing.id.as_str().to_owned()]
            .into_iter()
            .chain(text_beside_name(listing))
            .collect::<Vec<_>>()
            .join("\n"),
        target: HitTarget::SessionRow(position),
    }
}

pub(crate) fn relative_age(timestamp_ms: i64) -> String {
    let minutes = crate::engine::now_ms()
        .0
        .saturating_sub(timestamp_ms)
        .max(0)
        / 60_000;
    match minutes {
        0 => tr(strings::AGE_NOW),
        1..60 => t!(strings::AGE_MINUTES, count = minutes).to_string(),
        60..1440 => t!(strings::AGE_HOURS, count = minutes / 60).to_string(),
        _ => t!(strings::AGE_DAYS, count = minutes / 1440).to_string(),
    }
}
