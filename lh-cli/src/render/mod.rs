mod chrome;
mod overlay;
mod welcome;

use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
    widgets::{Block, Paragraph},
};

use crate::{
    app::state::AppState,
    composer, layout,
    status_line::{StatusInfo, status_line},
    terminal::apply_screen_highlight,
    transcript::{RenderCache, RenderedLine, apply_highlight, render_viewport},
};

pub use overlay::{OverlayInputMetrics, OverlayRenderResult, selection_lines, selection_lines_windowed};

pub struct RenderMetrics {
    pub transcript_area: Rect,
    pub composer_area: Rect,
    pub composer_scroll_top: usize,
    pub start_line: usize,
    pub total_lines: usize,
    pub clamped_scroll_offset: usize,
    pub all_lines: Vec<RenderedLine>,
    pub overlay_input: Option<OverlayInputMetrics>,
    pub frame_buffer: Buffer,
}

pub fn draw(frame: &mut Frame, state: &AppState, cache: &mut RenderCache) -> RenderMetrics {
    let area = frame.area();
    if state.theme.surface != Color::Reset {
        frame.render_widget(
            Block::default().style(Style::default().bg(state.theme.surface)),
            area,
        );
    }

    let mut metrics = RenderMetrics {
        transcript_area: Rect::default(),
        composer_area: Rect::default(),
        composer_scroll_top: 0,
        start_line: 0,
        total_lines: 0,
        clamped_scroll_offset: 0,
        all_lines: Vec::new(),
        overlay_input: None,
        frame_buffer: Buffer::empty(area),
    };

    if let Some(active_overlay) = &state.overlay
        && active_overlay.is_full_screen()
    {
        let result = overlay::draw_screen(frame, state, active_overlay, area);
        metrics.overlay_input = result.input;
        metrics.frame_buffer = frame.buffer_mut().clone();
        apply_screen_highlight(frame.buffer_mut(), state.screen_selection.as_ref());
        return metrics;
    }

    let composer_lines = state
        .active_session()
        .map(|session| composer::visual_line_count(&session.composer, area.width as usize))
        .unwrap_or(1);
    let task_count = state
        .active_session()
        .map(crate::app::update::footer_count)
        .unwrap_or(0);
    let dock_lines = overlay::dock_height(state.overlay.as_ref(), area.width, area.height);
    let regions = layout::compute(
        area.width,
        area.height,
        composer_lines,
        state.tabs.len(),
        task_count,
        state.footer.focused,
        state.toast.is_some(),
        dock_lines,
    );
    metrics.transcript_area = regions.transcript;
    metrics.composer_area = regions.composer;

    chrome::draw_header(frame, state, regions.header);
    if let Some(tabs) = regions.tabs {
        chrome::draw_tabs(frame, state, tabs);
    }

    if let Some(session) = state.active_session() {
        if session.transcript.is_empty() {
            welcome::draw_welcome(frame, state, regions.transcript);
        } else {
            let viewport = render_viewport(
                &session.transcript,
                regions.transcript.width as usize,
                regions.transcript.height as usize,
                state.brief_mode,
                state.reasoning_resent,
                &state.theme,
                cache,
            );
            let styled_lines = apply_highlight(
                &viewport.lines,
                viewport.start_line,
                state.drag_selection.as_ref(),
                &state.theme,
            );
            frame.render_widget(Paragraph::new(styled_lines), regions.transcript);
            metrics.start_line = viewport.start_line;
            metrics.total_lines = viewport.total_lines;
            metrics.clamped_scroll_offset = viewport.clamped_offset;
            metrics.all_lines = viewport.all_lines;
        }

        if let (Some(dock_area), Some(active_overlay)) = (regions.dock, &state.overlay) {
            let result = overlay::draw_dock(frame, state, active_overlay, dock_area);
            metrics.overlay_input = result.input;
        }

        if let (Some(toast_area), Some(toast)) = (regions.toast, &state.toast) {
            chrome::draw_toast(frame, &toast.text, toast.kind, toast_area, &state.theme);
        }

        let composer_focused = state.overlay.is_none() && !state.footer.focused;
        if let Some(rule) = regions.composer_top_rule {
            chrome::draw_hairline(frame, rule, &state.theme, composer_focused);
        }
        let placeholder = if session.read_only {
            Some("read-only session (esc or alt+w to close)")
        } else if session.transcript.is_empty() {
            Some("ask anything   / commands   @ files   ? keys")
        } else {
            None
        };
        let rendered_composer = composer::render_editor(
            &session.composer,
            regions.composer.width as usize,
            regions.composer.height as usize,
            &state.theme,
            composer_focused,
            placeholder,
        );
        metrics.composer_scroll_top = rendered_composer.scroll_top;
        frame.render_widget(Paragraph::new(rendered_composer.lines), regions.composer);
        if composer_focused {
            let cx = regions.composer.x + rendered_composer.cursor_col;
            let cy = regions.composer.y + rendered_composer.cursor_row;
            if cx < area.width && cy < area.height {
                frame.set_cursor_position((cx, cy));
            }
        }
        if let Some(rule) = regions.composer_bottom_rule {
            chrome::draw_hairline(frame, rule, &state.theme, composer_focused);
        }

        #[cfg(feature = "bundled")]
        let sandbox = Some(match &session.sandbox_summary {
            Some(summary) => format!("{} {}", rust_i18n::t!("status.sandbox_on"), summary),
            None => rust_i18n::t!("status.sandbox_on").to_string(),
        });
        #[cfg(not(feature = "bundled"))]
        let sandbox = None;
        let info = StatusInfo {
            mode: state.mode.clone(),
            model: session.model.clone(),
            effort: crate::models::effort_label(state.thinking).to_owned(),
            generation_rate: session.generation.rate(),
            running: session.running_turn,
            elapsed_ms: session
                .turn_started_ms
                .map(|start| crate::engine::now_ms().0.saturating_sub(start) as u64)
                .unwrap_or(0),
            queued: session.queued,
            sandbox,
            scroll_offset: metrics.clamped_scroll_offset,
            brief_mode: state.brief_mode,
            copy_mode: state.copy_mode,
            read_only: session.read_only,
            tick: state.tick,
            ctx_used: session.ctx_used,
            ctx_window: session.ctx_window,
            cache_hit: session.last_cache_hit,
            has_request: session.has_request,
        };
        frame.render_widget(
            Paragraph::new(status_line(&info, regions.status.width as usize, &state.theme)),
            regions.status,
        );

        if let Some(menu) = &session.menu
            && state.overlay.is_none()
        {
            overlay::draw_menu(frame, menu, regions.composer, state);
        }

        if let Some(tasks_area) = regions.tasks {
            let lines = crate::tasks::footer_lines(
                &session.tasks,
                &session.children,
                state.footer.selection,
                state.footer.focused,
                tasks_area.width as usize,
                tasks_area.height as usize,
                &state.theme,
            );
            frame.render_widget(Paragraph::new(lines), tasks_area);
        }
    }

    metrics.frame_buffer = frame.buffer_mut().clone();
    apply_screen_highlight(frame.buffer_mut(), state.screen_selection.as_ref());

    metrics
}
