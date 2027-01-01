use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{
    app::state::{AppState, Overlay},
    models::ModelEffortPicker,
    theme::Theme,
    ui::{HitMap, HitTarget, OverlayInputMetrics, truncate_ellipsis},
};

pub(crate) fn dock_height(
    overlay: Option<&Overlay>,
    width: u16,
    max_height: u16,
    theme: &Theme,
) -> u16 {
    let Some(Overlay::ModelEffort(picker)) = overlay else {
        return 0;
    };
    let content_lines =
        crate::models::model_effort_dock_content_height(picker, width.max(1) as usize, theme);
    let cap = (max_height.saturating_mul(3) / 5).max(10).min(max_height);
    (content_lines as u16).min(cap).max(6.min(max_height))
}

pub(crate) fn draw_model_dock(
    frame: &mut Frame<'_>,
    state: &AppState,
    picker: &ModelEffortPicker,
    area: Rect,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    if area.height == 0 || area.width == 0 {
        return None;
    }
    if area.height < 6 || area.width < 16 {
        draw_compact_model_dock(frame, state, picker, area, hit_map);
        return None;
    }
    let (row, start_col, prefix_cols) = crate::models::render_model_effort_dock(
        frame,
        area,
        picker,
        &state.theme,
        hit_map,
        state.active_scrollbar_drag,
    )?;
    let inner_width = (area.width as usize)
        .saturating_sub(4)
        .min(area.width as usize)
        .max(1);
    let input = OverlayInputMetrics {
        row,
        start_col,
        inner_width,
        prefix_cols,
        masked: false,
    };
    hit_map.push_target(
        Rect::new(start_col, row, inner_width as u16, 1),
        HitTarget::InlineInput(input),
    );
    Some(input)
}

fn draw_compact_model_dock(
    frame: &mut Frame<'_>,
    state: &AppState,
    picker: &ModelEffortPicker,
    area: Rect,
    hit_map: &mut HitMap,
) {
    let theme = &state.theme;
    let width = area.width as usize;
    let selected = picker
        .highlighted_reference()
        .or_else(|| picker.active_model.clone())
        .unwrap_or_else(|| rust_i18n::t!("app.no_model").to_string());
    let title = format!("{} · {}", picker.slot.label(), selected);
    let mut lines = vec![Line::from(Span::styled(
        truncate_ellipsis(&title, width),
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::BOLD),
    ))];
    if area.height >= 2 {
        let detail = if picker.in_effort_stage() {
            let (options, index) = picker.highlighted_effort_options();
            options
                .get(index)
                .map_or_else(|| picker.effort_editor.text(), Clone::clone)
        } else {
            let query = picker.search_editor.text();
            if query.is_empty() { selected } else { query }
        };
        lines.push(Line::from(Span::styled(
            truncate_ellipsis(&detail, width),
            Style::default().fg(theme.accent),
        )));
    }
    if area.height >= 3 {
        let hints = crate::models::model_effort_hints(picker)
            .into_iter()
            .map(|(key, label)| format!("{key} {label}"))
            .collect::<Vec<_>>()
            .join(" · ");
        lines.push(Line::from(Span::styled(
            truncate_ellipsis(&hints, width),
            Style::default().fg(theme.text_muted),
        )));
    }
    lines.truncate(area.height as usize);
    frame.render_widget(Paragraph::new(lines), area);
    hit_map.push_selection_region(area);
}
