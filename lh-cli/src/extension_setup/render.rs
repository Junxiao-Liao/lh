use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{ExtensionSetupFlow, strings};
use crate::{
    theme::Theme,
    ui::{
        HitMap, HitTarget, KeyHint, KvRow, PanelSpec, PanelTone, ScreenFrame, ScreenRenderMetrics,
        glyphs, register_action_bar_keys, render_action_bar_with_hits, render_form_dialog,
        render_kv_row, render_screen_with_metrics_hits, render_section_box,
    },
};

pub fn draw_extension_setup_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    flow: &ExtensionSetupFlow,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> ScreenRenderMetrics {
    let width = area.width as usize;
    let fields_label = rust_i18n::t!(strings::HINT_FIELDS).to_string();
    let save_label = rust_i18n::t!(strings::HINT_SAVE).to_string();
    let back_label = rust_i18n::t!(strings::HINT_BACK).to_string();
    let move_label = rust_i18n::t!(strings::HINT_MOVE).to_string();
    let open_label = rust_i18n::t!(strings::HINT_OPEN).to_string();
    let hints: Vec<KeyHint<'_>> = if flow.form_dialog().is_some() {
        vec![
            KeyHint {
                key: "↑↓",
                label: &fields_label,
            },
            KeyHint {
                key: "enter",
                label: &save_label,
            },
            KeyHint {
                key: "esc",
                label: &back_label,
            },
        ]
    } else {
        vec![
            KeyHint {
                key: "↑↓",
                label: &move_label,
            },
            KeyHint {
                key: "enter",
                label: &open_label,
            },
            KeyHint {
                key: "esc",
                label: &back_label,
            },
        ]
    };
    let action_bar = render_action_bar_with_hits(&hints, width, theme);
    let metrics = render_screen_with_metrics_hits(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &["lh", &rust_i18n::t!(super::strings::BREADCRUMB)],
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
    if body.height == 0 {
        return metrics;
    }
    if let Some(dialog) = flow.form_dialog() {
        render_form_dialog(frame, body, dialog, theme, hit_map);
        if let Some((message, is_error)) = &flow.status_message {
            let color = if *is_error {
                theme.error
            } else {
                theme.success
            };
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    message.clone(),
                    Style::default().fg(color),
                ))),
                Rect::new(
                    body.x + 2,
                    body.bottom().saturating_sub(2),
                    body.width.saturating_sub(4),
                    1,
                ),
            );
        }
        return metrics;
    }

    let mut y = body.y;
    let intro = rust_i18n::t!(strings::MENU_INTRO).to_string();
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::raw(glyphs::EMPTY_GUTTER),
            Span::styled(intro, Style::default().fg(theme.text_muted)),
        ])),
        Rect::new(body.x, y, body.width, 1),
    );
    y = y.saturating_add(2);
    let panel_height = body.bottom().saturating_sub(y);
    if panel_height < 3 {
        return metrics;
    }
    let title = rust_i18n::t!(strings::TITLE).to_string();
    let (inner, _) = render_section_box(
        frame,
        Rect::new(body.x, y, body.width, panel_height),
        &PanelSpec {
            title: Some(&title),
            badge: None,
            focused: true,
            tone: PanelTone::Accent,
            fill_bg: Some(theme.surface_raised),
        },
        true,
        theme,
    );
    hit_map.push_selection_region(inner);
    for (position, (_, item)) in flow.selection.visible().iter().enumerate() {
        if position as u16 >= inner.height {
            break;
        }
        let focused = flow.selection.selected_position() == position;
        let row = render_kv_row(
            &KvRow {
                label: item,
                value: "",
                meta: "",
                inherited: false,
                focused,
                muted_value: false,
                warning: false,
                prefix: None,
            },
            30,
            inner.width as usize,
            theme,
        );
        let row_y = inner.y + position as u16;
        frame.render_widget(
            Paragraph::new(row),
            Rect::new(inner.x, row_y, inner.width, 1),
        );
        hit_map.push_target(
            Rect::new(inner.x, row_y, inner.width, 1),
            HitTarget::ExtensionSetupRow(position),
        );
    }
    if let Some((message, is_error)) = &flow.status_message {
        let color = if *is_error {
            theme.error
        } else {
            theme.success
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                message.clone(),
                Style::default().fg(color),
            ))),
            Rect::new(
                inner.x + 2,
                inner.bottom().saturating_sub(2),
                inner.width.saturating_sub(4),
                1,
            ),
        );
    }
    let reference_y = inner.bottom().saturating_sub(4);
    if reference_y > inner.y + flow.selection.len() as u16 {
        let reference = rust_i18n::t!(strings::REFERENCE).to_string();
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                reference,
                Style::default()
                    .fg(theme.text_faint)
                    .add_modifier(Modifier::DIM),
            ))),
            Rect::new(inner.x + 2, reference_y, inner.width.saturating_sub(4), 3),
        );
    }
    metrics
}
