use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
};
use rust_i18n::t;

use super::{overlay::BtwOverlay, strings};
use crate::{
    theme::Theme,
    transcript::{render_markdown, wrap_line},
    ui::viewport::{LineWindow, LineWindowView, draw_line_window},
    ui::{
        HitMap, KeyHint, PanelTone, ScreenFrame, ScreenRenderMetrics, ScrollZone, ScrollbarZone,
        box_lines, register_action_bar_keys, render_action_bar_with_hits,
        render_screen_with_metrics_hits,
    },
};

pub struct BtwOverlayRender {
    pub screen: ScreenRenderMetrics,
}

fn tr(key: &str) -> String {
    t!(key).to_string()
}

pub struct BtwDrawSpec<'a> {
    pub overlay: &'a BtwOverlay,
    pub tick: usize,
    pub dragging: bool,
}

pub fn draw_btw_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: &BtwDrawSpec<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> BtwOverlayRender {
    let BtwDrawSpec {
        overlay,
        tick,
        dragging,
    } = *spec;
    let hint_pairs = [
        ("↑↓/pgup/pgdn", tr(strings::HINT_SCROLL)),
        ("esc", tr(strings::HINT_CLOSE)),
    ];
    let hints: Vec<KeyHint<'_>> = hint_pairs
        .iter()
        .map(|(key, label)| KeyHint {
            key,
            label: label.as_str(),
        })
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, area.width as usize, theme);
    let title = tr(strings::TITLE);
    let metrics = render_screen_with_metrics_hits(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &[title.as_str()],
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
    if body.width == 0 || body.height == 0 {
        return BtwOverlayRender { screen: metrics };
    }
    let mut lines = btw_lines(overlay, body.width as usize, tick, theme);
    if lines.len() > body.height as usize && body.width > 1 {
        lines = btw_lines(overlay, body.width.saturating_sub(1) as usize, tick, theme);
    }
    let window = LineWindow::new(lines);
    draw_line_window(
        frame,
        body,
        &window,
        LineWindowView {
            scroll: Some(overlay.scroll),
            scroll_zone: ScrollZone::OverlayPrimary,
            scrollbar_zone: ScrollbarZone::OverlayPrimary,
            dragging,
        },
        hit_map,
        theme,
    );
    BtwOverlayRender { screen: metrics }
}

fn btw_lines(overlay: &BtwOverlay, width: usize, tick: usize, theme: &Theme) -> Vec<Line<'static>> {
    let inner_width = width.saturating_sub(4).max(1);
    let question_lines = wrap_line(&overlay.question, inner_width)
        .into_iter()
        .map(|line| {
            Line::from(Span::styled(
                line,
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(ratatui::style::Modifier::BOLD),
            ))
        })
        .collect();
    let mut lines = box_lines(
        Some(&tr(strings::QUESTION)),
        Some(&tr(strings::NOT_RECORDED)),
        question_lines,
        width,
        false,
        PanelTone::Default,
        theme,
    );
    lines.push(Line::default());
    let spinner = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"]
        .get(tick % 10)
        .copied()
        .unwrap_or("⠋");
    let answer_title = if overlay.pending {
        format!(
            "{} · {spinner} {}",
            tr(strings::ANSWER),
            tr(strings::STREAMING)
        )
    } else {
        format!("{} · {}", tr(strings::ANSWER), tr(strings::DONE))
    };
    lines.extend(box_lines(
        Some(&answer_title),
        None,
        answer_lines(overlay, inner_width, tick, theme),
        width,
        true,
        PanelTone::Default,
        theme,
    ));
    lines
}

fn answer_lines(
    overlay: &BtwOverlay,
    width: usize,
    tick: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    if !overlay.answer.is_empty() {
        lines.extend(
            render_markdown(&overlay.answer, width, theme)
                .into_iter()
                .map(|rendered| rendered.line),
        );
    }
    if let Some(error) = &overlay.error {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        let failure = t!(strings::FAILED, detail = error.as_str()).to_string();
        for line in wrap_line(&failure, width) {
            lines.push(Line::from(Span::styled(
                line,
                Style::default().fg(theme.error),
            )));
        }
    } else if overlay.cancelled {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.push(Line::from(Span::styled(
            tr(strings::CANCELLED),
            Style::default().fg(theme.warning),
        )));
    } else if overlay.pending && overlay.answer.is_empty() {
        let _ = tick;
        lines.push(Line::from(Span::styled(
            tr(strings::PENDING),
            Style::default().fg(theme.text_muted),
        )));
    } else if lines.is_empty() {
        lines.push(Line::default());
    }
    lines
}
