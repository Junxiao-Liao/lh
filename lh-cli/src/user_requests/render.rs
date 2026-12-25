use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::{
    queue::UserRequest,
    strings::{HINT_LEAVE_DRAFT, POSITION, WAITING_BELOW},
};
use crate::{
    app::state::AppState,
    approval::{ApprovalDockSpec, approval_dock_height, draw_approval_dock},
    question::{QuestionDockSpec, draw_question_dock, question_dock_height},
    theme::Theme,
    ui::{HitMap, OverlayInputMetrics, ScrollbarZone, truncate_ellipsis},
};

const SMALL_SCREEN_ROWS: u16 = 20;

pub fn request_dock_height(state: &AppState, width: u16, height: u16) -> u16 {
    let Some(request) = state.active_request() else {
        return 0;
    };
    let waiting = state.user_requests.waiting();
    let width = width.max(1) as usize;
    let wanted = match request {
        UserRequest::Approval(view) => approval_dock_height(view, waiting, width, &state.theme),
        UserRequest::Question { view, .. } => {
            question_dock_height(view, waiting, width, &state.theme)
        }
    };
    let limit = (height.saturating_mul(3) / 4).max(height.min(SMALL_SCREEN_ROWS));
    u16::try_from(wanted).unwrap_or(u16::MAX).min(limit)
}

pub fn draw_request_dock(
    frame: &mut Frame<'_>,
    state: &AppState,
    area: Rect,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    let request = state.active_request()?;
    let focus = state.request_focus(crate::engine::unix_ms())?;
    let waiting = state.user_requests.waiting();
    let dragging_scrollbar = state.active_scrollbar_drag == Some(ScrollbarZone::OverlayPrimary);
    match request {
        UserRequest::Approval(view) => {
            draw_approval_dock(
                frame,
                &ApprovalDockSpec {
                    area,
                    view,
                    waiting,
                    focus,
                    theme: &state.theme,
                    dragging_scrollbar,
                },
                hit_map,
            );
            None
        }
        UserRequest::Question { view, .. } => draw_question_dock(
            frame,
            &QuestionDockSpec {
                area,
                view,
                waiting,
                focus,
                theme: &state.theme,
                dragging_scrollbar,
            },
            hit_map,
        ),
    }
}

pub fn draw_covered_notice(frame: &mut Frame<'_>, state: &AppState, area: Rect) {
    let question = match state.user_requests.current() {
        Some(UserRequest::Approval(view)) => view.question.clone(),
        Some(UserRequest::Question { view, .. }) => view.shown_question().to_owned(),
        None => return,
    };
    let text = format!(" {}", t!(WAITING_BELOW, question = question));
    frame.render_widget(
        Paragraph::new(Line::styled(
            truncate_ellipsis(&text, area.width as usize),
            Style::default()
                .fg(state.theme.warning)
                .add_modifier(Modifier::BOLD),
        )),
        area,
    );
}

pub fn position_label(waiting: usize, theme: &Theme) -> Vec<Span<'static>> {
    if waiting < 2 {
        return Vec::new();
    }
    vec![Span::styled(
        t!(POSITION, total = waiting).to_string(),
        Style::default().fg(theme.text_muted),
    )]
}

pub fn focus_hints() -> Vec<(String, String)> {
    vec![("esc".to_owned(), t!(HINT_LEAVE_DRAFT).to_string())]
}
