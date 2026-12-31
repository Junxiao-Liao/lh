use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
};

use super::OverlayRenderResult;
use crate::{
    app::state::{AppState, Overlay},
    ui::{
        HitMap, KeyHint, ScreenFrame, ScrollbarZone, TextScroll, register_action_bar_keys,
        render_action_bar_with_hits, render_screen, strings, tr,
    },
};

const TITLE_AND_FOOTER_HEIGHT: u16 = 4;
const SIDE_MARGINS: usize = 2;
const PLAIN_TEXT_MARGIN: usize = 2;

struct TextScreen<'a> {
    breadcrumbs: &'a [&'a str],
    note: Option<(String, Color)>,
    margin: usize,
    scroll: TextScroll,
}

pub(super) fn draw_help(
    frame: &mut Frame<'_>,
    state: &AppState,
    scroll: TextScroll,
    area: Rect,
    hit_map: &mut HitMap,
) -> OverlayRenderResult {
    let screen = TextScreen {
        breadcrumbs: &[&tr("help.breadcrumb")],
        note: None,
        margin: 0,
        scroll,
    };
    draw_text_screen(frame, state, area, &screen, hit_map, |width| {
        crate::help::render(width, &state.theme)
    })
}

pub(super) fn draw_context(
    frame: &mut Frame<'_>,
    state: &AppState,
    overlay: &Overlay,
    area: Rect,
    hit_map: &mut HitMap,
) -> OverlayRenderResult {
    let Overlay::Context {
        report,
        totals,
        scroll,
    } = overlay
    else {
        return OverlayRenderResult::default();
    };
    let screen = TextScreen {
        breadcrumbs: &[&tr("context.breadcrumb")],
        note: None,
        margin: 0,
        scroll: *scroll,
    };
    draw_text_screen(frame, state, area, &screen, hit_map, |width| {
        crate::context::render(report, totals.as_ref(), width, &state.theme)
    })
}

pub(super) fn draw_task_output(
    frame: &mut Frame<'_>,
    state: &AppState,
    task: &crate::tasks::TaskOutput,
    scroll: TextScroll,
    area: Rect,
    hit_map: &mut HitMap,
) -> OverlayRenderResult {
    let screen = TextScreen {
        breadcrumbs: &[&tr("tasks.breadcrumb")],
        note: Some(crate::tasks::state_note(task, state.tick, &state.theme)),
        margin: PLAIN_TEXT_MARGIN,
        scroll,
    };
    draw_text_screen(frame, state, area, &screen, hit_map, |width| {
        crate::tasks::output_lines(task, width, &state.theme)
    })
}

pub(super) fn draw_workflow_text(
    frame: &mut Frame<'_>,
    state: &AppState,
    run: &lh_core::api::dynamic_workflows::DynamicWorkflowRunDetails,
    scroll: TextScroll,
    area: Rect,
    hit_map: &mut HitMap,
) -> OverlayRenderResult {
    let [title, name] = crate::dynamic_workflows::run_text_breadcrumbs(run);
    let screen = TextScreen {
        breadcrumbs: &[&title, &name],
        note: None,
        margin: PLAIN_TEXT_MARGIN,
        scroll,
    };
    draw_text_screen(frame, state, area, &screen, hit_map, |width| {
        crate::dynamic_workflows::run_text_lines(run, width, &state.theme)
    })
}

pub(super) fn draw_btw(
    frame: &mut Frame<'_>,
    state: &AppState,
    overlay: &crate::btw::BtwOverlay,
    area: Rect,
    hit_map: &mut HitMap,
) -> OverlayRenderResult {
    let screen = TextScreen {
        breadcrumbs: &[&tr(crate::btw::TITLE)],
        note: Some((tr(crate::btw::NOT_SAVED), state.theme.text_muted)),
        margin: PLAIN_TEXT_MARGIN,
        scroll: overlay.scroll,
    };
    draw_text_screen(frame, state, area, &screen, hit_map, |width| {
        crate::btw::btw_lines(overlay, state.tick, width, &state.theme)
    })
}

fn draw_text_screen(
    frame: &mut Frame<'_>,
    state: &AppState,
    area: Rect,
    screen: &TextScreen<'_>,
    hit_map: &mut HitMap,
    lines_at: impl Fn(usize) -> Vec<Line<'static>>,
) -> OverlayRenderResult {
    let theme = &state.theme;
    let width = (area.width as usize)
        .saturating_sub(SIDE_MARGINS + screen.margin)
        .max(20);
    let height = usize::from(area.height.saturating_sub(TITLE_AND_FOOTER_HEIGHT));
    let lines = lines_at(width);
    let scrolls = lines.len() > height;
    let lines = if scrolls { lines_at(width - 1) } else { lines };
    let body = lines
        .into_iter()
        .map(|mut line| {
            line.spans.insert(0, Span::raw(" ".repeat(screen.margin)));
            line
        })
        .collect();
    let (scroll_label, close_label) = (tr(strings::HINT_SCROLL), tr(strings::HINT_CLOSE));
    let scroll_hint = KeyHint {
        key: "↑↓",
        label: &scroll_label,
    };
    let close_hint = KeyHint {
        key: "esc",
        label: &close_label,
    };
    let hints: Vec<KeyHint<'_>> = scrolls
        .then_some(scroll_hint)
        .into_iter()
        .chain([close_hint])
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, area.width as usize, theme);
    let note = screen.note.clone();
    let metrics = render_screen(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: screen.breadcrumbs,
            right_chips: note
                .map(|(text, color)| Span::styled(text, Style::default().fg(color)))
                .into_iter()
                .collect(),
            body,
            bottom_line: action_bar.line.clone(),
            scroll: screen.scroll.offset(),
        },
        theme,
        state.active_scrollbar_drag == Some(ScrollbarZone::OverlayPrimary),
        hit_map,
    );
    register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
    OverlayRenderResult {
        input: None,
        screen: Some(metrics),
        manages_scroll_zones: false,
    }
}
