use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    effort_choice::{EffortChoiceRender, render_effort_choice},
    model_effort::ModelEffortPicker,
    model_list::{ModelListRender, render_model_list},
    strings::{
        HINT_BACK, HINT_CANCEL, HINT_CHOOSE, HINT_NEXT_EFFORT, HINT_SELECT, HINT_SKIP_AUTO, TITLE,
    },
};
use crate::{
    theme::Theme,
    ui::{
        HitMap, HitTarget, KeyHint, PinnedDockFrame, PinnedDockMetrics, ScrollZone, ScrollbarState,
        ScrollbarZone, register_action_bar_keys, register_scope_chips, render_action_bar_with_hits,
        render_dock_with_pinned, render_scope_chips, render_scrollbar, title_row_right_start, tr,
    },
};

const DOCK_CHROME_HEIGHT: usize = 4;
const PREFERRED_LIST_HEIGHT: usize = 12;

enum DockBody {
    Models(ModelListRender),
    Effort(EffortChoiceRender),
}

impl DockBody {
    fn render(picker: &ModelEffortPicker, width: usize, height: usize, theme: &Theme) -> Self {
        if picker.in_effort_stage() {
            Self::Effort(render_effort_choice(picker, width, theme))
        } else {
            Self::Models(render_model_list(
                picker,
                width,
                height,
                picker.list_scroll,
                theme,
            ))
        }
    }

    fn lines(&self) -> &[Line<'static>] {
        match self {
            Self::Models(list) => &list.lines,
            Self::Effort(effort) => &effort.lines,
        }
    }

    fn cursor(&self) -> Option<(usize, usize)> {
        match self {
            Self::Models(list) => Some((0, list.cursor_column)),
            Self::Effort(effort) => effort
                .cursor_column
                .map(|column| (effort.effort_line, column)),
        }
    }
}

pub fn model_effort_dock_content_height(
    picker: &ModelEffortPicker,
    width: usize,
    theme: &Theme,
) -> usize {
    DockBody::render(picker, width, PREFERRED_LIST_HEIGHT, theme)
        .lines()
        .len()
        + DOCK_CHROME_HEIGHT
}

pub fn render_model_effort_dock(
    frame: &mut Frame<'_>,
    area: Rect,
    picker: &ModelEffortPicker,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging_scrollbar: Option<ScrollbarZone>,
) -> Option<(u16, u16, usize)> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let width = area.width as usize;
    let title = dock_title(picker, theme);
    let scope_chips = render_scope_chips(picker.scope, theme);
    let body_height = (area.height as usize).saturating_sub(DOCK_CHROME_HEIGHT);
    let body = DockBody::render(picker, width, body_height, theme);
    let hint_labels = model_effort_hints(picker);
    let hints: Vec<KeyHint<'_>> = hint_labels
        .iter()
        .map(|(key, label)| KeyHint { key, label })
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, width, theme);
    let metrics = render_dock_with_pinned(
        frame,
        area,
        PinnedDockFrame {
            title_left: title.clone(),
            title_right: scope_chips.spans.clone(),
            body: body.lines().to_vec(),
            pinned_footer: Vec::new(),
            bottom_line: action_bar.line.clone(),
            scroll: 0,
            dragging_scrollbar: dragging_scrollbar == Some(ScrollbarZone::OverlayPrimary),
        },
        theme,
        hit_map,
    );
    hit_map.push_scroll_zone(metrics.body_area, ScrollZone::OverlayPrimary);
    if let Some(start) = title_row_right_start(&title, &scope_chips.spans, width) {
        register_scope_chips(
            &scope_chips,
            area.x.saturating_add(start as u16),
            metrics.title_row_y,
            hit_map,
        );
    }
    match &body {
        DockBody::Models(list) => {
            let dragging = dragging_scrollbar == Some(ScrollbarZone::OverlayList);
            register_model_list(frame, metrics.body_area, list, dragging, theme, hit_map);
        }
        DockBody::Effort(effort) => register_effort_options(metrics.body_area, effort, hit_map),
    }
    register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
    cursor_position(&metrics, body.cursor())
}

fn cursor_position(
    metrics: &PinnedDockMetrics,
    cursor: Option<(usize, usize)>,
) -> Option<(u16, u16, usize)> {
    let (line, column) = cursor?;
    (line < metrics.body_area.height as usize).then_some((
        metrics.body_area.y.saturating_add(line as u16),
        metrics.body_area.x,
        column,
    ))
}

fn dock_title(picker: &ModelEffortPicker, theme: &Theme) -> Vec<Span<'static>> {
    vec![
        Span::styled(
            tr(TITLE),
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" · ", Style::default().fg(theme.text_faint)),
        Span::styled(picker.slot.label(), Style::default().fg(theme.text_muted)),
    ]
}

pub fn model_effort_hints(picker: &ModelEffortPicker) -> Vec<(&'static str, String)> {
    if picker.in_effort_stage() {
        let choose = (!picker.effort_is_number()).then(|| ("←→", t!(HINT_CHOOSE).to_string()));
        let leave = if picker.can_go_back_to_models() {
            HINT_BACK
        } else {
            HINT_CANCEL
        };
        return choose
            .into_iter()
            .chain([
                ("enter", t!(HINT_SELECT).to_string()),
                ("esc", t!(leave).to_string()),
            ])
            .collect();
    }
    let enter = if picker.is_skip_selected() {
        HINT_SKIP_AUTO
    } else if !picker.is_inherit_selected() && picker.highlighted_supports_reasoning() {
        HINT_NEXT_EFFORT
    } else {
        HINT_SELECT
    };
    vec![
        ("↑↓", t!(HINT_CHOOSE).to_string()),
        ("enter", t!(enter).to_string()),
        ("esc", t!(HINT_CANCEL).to_string()),
    ]
}

fn register_effort_options(area: Rect, effort: &EffortChoiceRender, hit_map: &mut HitMap) {
    if effort.effort_line >= area.height as usize {
        return;
    }
    for (start, end, index) in &effort.option_hits {
        hit_map.push_target(
            Rect::new(
                area.x.saturating_add(*start as u16),
                area.y.saturating_add(effort.effort_line as u16),
                end.saturating_sub(*start) as u16,
                1,
            ),
            HitTarget::ModelEffortOption(*index),
        );
    }
}

fn register_model_list(
    frame: &mut Frame<'_>,
    area: Rect,
    list: &ModelListRender,
    dragging: bool,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    let visible_rows = list
        .list_height
        .min((area.height as usize).saturating_sub(list.list_start_line));
    if visible_rows == 0 {
        return;
    }
    let first_row = area.y.saturating_add(list.list_start_line as u16);
    let list_area = Rect::new(area.x, first_row, area.width, visible_rows as u16);
    hit_map.push_scroll_zone(list_area, ScrollZone::OverlayList);
    for (line, position) in list.row_hits.iter().take(visible_rows) {
        hit_map.push_target(
            Rect::new(
                area.x,
                area.y.saturating_add(*line as u16),
                area.width.saturating_sub(1),
                1,
            ),
            HitTarget::ModelRow(*position),
        );
    }
    if list.total_items <= visible_rows {
        return;
    }
    let track = Rect::new(
        area.x.saturating_add(area.width.saturating_sub(1)),
        first_row,
        1,
        visible_rows as u16,
    );
    let state = ScrollbarState {
        total_items: list.total_items,
        viewport_items: visible_rows,
        offset: list.list_offset,
    };
    if let Some(scrollbar) = render_scrollbar(frame, track, state, theme, dragging) {
        hit_map.push_scrollbar(ScrollbarZone::OverlayList, scrollbar, visible_rows);
    }
}
