use ratatui::{Frame, layout::Rect};

use super::{ExtensionSetupFlow, flow::MENU, strings};
use crate::{
    theme::Theme,
    ui::{
        FormDialog, HitMap, HitTarget, PickListSpec, PickRow, ScreenRenderMetrics,
        StatusBannerTone, draw_empty_screen, draw_empty_screen_with_scope, draw_notice,
        draw_pick_list, render_form_dialog, tr,
    },
};

pub fn draw_extension_setup_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    flow: &ExtensionSetupFlow,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> ScreenRenderMetrics {
    let hints = flow
        .form_dialog()
        .map_or_else(menu_hints, FormDialog::key_hints);
    let crumb = tr(strings::BREADCRUMB);
    let crumbs = [crumb.as_str()];
    let screen = if flow.has_scope() {
        draw_empty_screen_with_scope(frame, area, (&crumbs, flow.scope), &hints, theme, hit_map)
    } else {
        draw_empty_screen(frame, area, &crumbs, &hints, theme, hit_map)
    };
    let notice = flow.status_message.as_ref().map(|(text, is_error)| {
        let tone = if *is_error {
            StatusBannerTone::Error
        } else {
            StatusBannerTone::Success
        };
        (text.as_str(), tone)
    });
    if let Some(dialog) = flow.form_dialog() {
        let rest = draw_notice(frame, screen.body_area, notice, theme, hit_map);
        render_form_dialog(frame, rest, dialog, theme, hit_map);
        return screen;
    }
    let rows: Vec<PickRow> = MENU
        .iter()
        .enumerate()
        .map(|(position, (name, about))| PickRow {
            name: tr(name),
            detail: tr(about),
            detail_color: None,
            about: String::new(),
            target: HitTarget::ExtensionSetupRow(position),
        })
        .collect();
    draw_pick_list(
        frame,
        screen.body_area,
        &PickListSpec {
            search: None,
            rows: &rows,
            selected: Some(flow.selection.selected_position()),
            empty_text: "",
            notice,
            scroll: None,
            dragging: false,
        },
        theme,
        hit_map,
    );
    screen
}

fn menu_hints() -> Vec<(&'static str, String)> {
    vec![
        ("↑↓", tr(strings::HINT_MOVE)),
        ("enter", tr(strings::HINT_OPEN)),
        ("esc", tr(strings::HINT_BACK)),
    ]
}
