mod chrome;
mod hover;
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
    status_line::{StatusInfo, status_line_with_hits},
    terminal::apply_screen_highlight,
    transcript::{RenderCache, RenderedLine, apply_highlight, render_viewport},
    ui::{ScrollbarState, render_scrollbar},
};

pub use crate::ui::{HitMap, HitTarget, OverlayInputMetrics, ScrollZone, ScrollbarZone};
pub use overlay::{OverlayRenderResult, selection_lines, selection_lines_windowed};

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
    pub hit_map: HitMap,
}


fn overlay_shows_keys_shortcut(_overlay: &crate::app::state::Overlay) -> bool {
    false
}

fn register_overlay_hits(
    hit_map: &mut HitMap,
    area: Rect,
    result: &OverlayRenderResult,
    show_help_shortcut: bool,
) {
    if !result.manages_scroll_zones {
        let scroll_area = result.screen.map(|screen| screen.body_area).unwrap_or(area);
        hit_map.push_scroll_zone(scroll_area, ScrollZone::OverlayPrimary);
    }
    if let Some(screen) = result.screen
        && let Some(scrollbar) = screen.scrollbar
    {
        hit_map.push_scrollbar(
            ScrollbarZone::OverlayPrimary,
            scrollbar,
            scrollbar.viewport_items,
        );
    }
    if let Some(input) = result.input {
        hit_map.push_target(
            Rect::new(
                input.start_col,
                input.row,
                input.inner_width.min(u16::MAX as usize) as u16,
                1,
            ),
            HitTarget::InlineInput(input),
        );
    }
    if show_help_shortcut && let Some(screen) = result.screen {
        let help_width = 6u16;
        hit_map.push_target(
            Rect::new(
                area.x.saturating_add(area.width.saturating_sub(help_width + 1)),
                screen.bottom_row_y,
                help_width.min(area.width),
                1,
            ),
            HitTarget::HelpShortcut,
        );
    }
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
        hit_map: HitMap::default(),
    };

    if let Some(active_overlay) = &state.overlay
        && active_overlay.is_full_screen()
    {
        let result = overlay::draw_screen(frame, state, active_overlay, area, &mut metrics.hit_map);
        metrics.overlay_input = result.input;
        register_overlay_hits(&mut metrics.hit_map, area, &result, overlay_shows_keys_shortcut(active_overlay));
        hover::apply_hover_highlight(
            frame.buffer_mut(),
            &metrics.hit_map,
            state.hover_target.as_ref(),
            &state.theme,
        );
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
    let dock_lines = overlay::dock_height(state.overlay.as_ref(), area.width, area.height, &state.theme);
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

    chrome::draw_header(frame, state, regions.header, &mut metrics.hit_map);
    if let Some(rule) = regions.header_rule {
        chrome::draw_hairline(frame, rule, &state.theme, false);
    }
    if let Some(tabs) = regions.tabs {
        chrome::draw_tabs(frame, state, tabs, &mut metrics.hit_map);
    }

    if let Some(session) = state.active_session() {
        if session.transcript.is_empty() {
            welcome::draw_welcome(frame, state, regions.transcript, &mut metrics.hit_map);
        } else {
            let viewport_height = regions.transcript.height as usize;
            let mut render_width = regions.transcript.width as usize;
            let mut viewport = render_viewport(
                &session.transcript,
                render_width,
                viewport_height,
                state.brief_mode,
                &state.theme,
                cache,
                state.tick,
            );
            if viewport.total_lines > viewport_height && render_width > 1 {
                render_width -= 1;
                viewport = render_viewport(
                    &session.transcript,
                    render_width,
                    viewport_height,
                    state.brief_mode,
                    &state.theme,
                    cache,
                    state.tick,
                );
            }
            let styled_lines = apply_highlight(
                &viewport.lines,
                viewport.start_line,
                state.drag_selection.as_ref(),
                &state.theme,
            );
            let text_area = Rect::new(
                regions.transcript.x,
                regions.transcript.y,
                render_width.min(u16::MAX as usize) as u16,
                regions.transcript.height,
            );
            frame.render_widget(Paragraph::new(styled_lines), text_area);
            metrics.start_line = viewport.start_line;
            metrics.total_lines = viewport.total_lines;
            metrics.clamped_scroll_offset = viewport.clamped_offset;
            let end_line = viewport.start_line + viewport.lines.len();
            for (absolute_row, block_index) in &viewport.toggleable_rows {
                if *absolute_row >= viewport.start_line && *absolute_row < end_line {
                    let row = regions.transcript.y + (*absolute_row - viewport.start_line) as u16;
                    metrics.hit_map.push_target(
                        Rect::new(regions.transcript.x, row, text_area.width, 1),
                        HitTarget::TranscriptToggleBlock(*block_index),
                    );
                }
            }
            metrics.all_lines = viewport.all_lines;
            metrics.hit_map.push_scroll_zone(regions.transcript, ScrollZone::Transcript);
            if viewport.total_lines > viewport_height {
                let max_offset = viewport.total_lines.saturating_sub(viewport_height);
                if let Some(scrollbar) = render_scrollbar(
                    frame,
                    regions.transcript,
                    ScrollbarState {
                        total_items: viewport.total_lines,
                        viewport_items: viewport_height,
                        offset: max_offset.saturating_sub(viewport.clamped_offset),
                    },
                    &state.theme,
                    state.active_scrollbar_drag == Some(ScrollbarZone::Transcript),
                ) {
                    metrics.hit_map.push_scrollbar(
                        ScrollbarZone::Transcript,
                        scrollbar,
                        viewport_height,
                    );
                }
            }
        }

        if let (Some(dock_area), Some(active_overlay)) = (regions.dock, &state.overlay) {
            let result = overlay::draw_dock(frame, state, active_overlay, dock_area, &mut metrics.hit_map);
            metrics.overlay_input = result.input;
        }

        if let (Some(toast_area), Some(toast)) = (regions.toast, &state.toast) {
            let toast_width = chrome::draw_toast(frame, &toast.text, toast.kind, toast_area, &state.theme);
            metrics.hit_map.push_target(
                Rect::new(toast_area.x, toast_area.y, toast_width, 1),
                HitTarget::ToastDismiss,
            );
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
        metrics.hit_map.push_target(regions.composer, HitTarget::Composer);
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
            read_only: session.read_only,
            tick: state.tick,
            ctx_used: session.ctx_used,
            ctx_window: session.ctx_window,
            cache_hit: session.last_cache_hit,
            has_request: session.has_request,
        };
        let rendered_status = status_line_with_hits(&info, regions.status.width as usize, &state.theme);
        for (start_col, end_col, target) in rendered_status.hits {
            metrics.hit_map.push_target(
                Rect::new(
                    regions.status.x.saturating_add(start_col),
                    regions.status.y,
                    end_col.saturating_sub(start_col),
                    1,
                ),
                target,
            );
        }
        frame.render_widget(Paragraph::new(rendered_status.line), regions.status);

        if let Some(menu) = &session.menu
            && state.overlay.is_none()
        {
            overlay::draw_menu(frame, menu, regions.composer, state, &mut metrics.hit_map);
        }

        if let Some(tasks_area) = regions.tasks {
            let rendered_tasks = crate::tasks::footer_lines(
                &session.tasks,
                &session.children,
                &state.footer,
                tasks_area.width as usize,
                tasks_area.height as usize,
                &state.theme,
                state.tick,
            );
            let show_tasks_scrollbar = rendered_tasks.total_items > rendered_tasks.rows.len()
                && !rendered_tasks.rows.is_empty();
            metrics.hit_map.push_scroll_zone(tasks_area, ScrollZone::TasksFooter);
            let row_width = if show_tasks_scrollbar {
                tasks_area.width.saturating_sub(1)
            } else {
                tasks_area.width
            };
            for (row_offset, absolute_index) in &rendered_tasks.rows {
                metrics.hit_map.push_target(
                    Rect::new(
                        tasks_area.x,
                        tasks_area.y.saturating_add(*row_offset as u16),
                        row_width,
                        1,
                    ),
                    HitTarget::TaskFooterRow(*absolute_index),
                );
            }
            if !state.footer.focused && rendered_tasks.total_items > 0 && tasks_area.width >= 10 {
                let cue_width = 8u16;
                metrics.hit_map.push_target(
                    Rect::new(
                        tasks_area.right().saturating_sub(cue_width),
                        tasks_area.y,
                        cue_width,
                        1,
                    ),
                    HitTarget::TasksFooterFocus,
                );
            }
            if let Some(action_bar) = &rendered_tasks.action_bar {
                let action_row = tasks_area.bottom().saturating_sub(1);
                for (start, end, index) in &action_bar.hint_ranges {
                    let key = match index {
                        0 => Some(crate::terminal::Key::Enter),
                        1 => Some(crate::terminal::Key::Esc),
                        _ => None,
                    };
                    if let Some(key) = key {
                        metrics.hit_map.push_target(
                            Rect::new(
                                tasks_area.x.saturating_add(*start),
                                action_row,
                                end.saturating_sub(*start),
                                1,
                            ),
                            HitTarget::MainKey(key),
                        );
                    }
                }
            }
            frame.render_widget(Paragraph::new(rendered_tasks.lines), tasks_area);
            if show_tasks_scrollbar {
                let first_row = rendered_tasks.rows[0].0;
                let track = Rect::new(
                    tasks_area.x,
                    tasks_area.y.saturating_add(first_row as u16),
                    tasks_area.width,
                    rendered_tasks.rows.len() as u16,
                );
                if let Some(scrollbar) = render_scrollbar(
                    frame,
                    track,
                    ScrollbarState {
                        total_items: rendered_tasks.total_items,
                        viewport_items: rendered_tasks.rows.len(),
                        offset: rendered_tasks.offset,
                    },
                    &state.theme,
                    state.active_scrollbar_drag == Some(ScrollbarZone::TasksFooter),
                ) {
                    metrics.hit_map.push_scrollbar(
                        ScrollbarZone::TasksFooter,
                        scrollbar,
                        rendered_tasks.rows.len(),
                    );
                }
            }
        }
    }

    hover::apply_hover_highlight(
        frame.buffer_mut(),
        &metrics.hit_map,
        state.hover_target.as_ref(),
        &state.theme,
    );
    metrics.frame_buffer = frame.buffer_mut().clone();
    apply_screen_highlight(frame.buffer_mut(), state.screen_selection.as_ref());

    metrics
}
