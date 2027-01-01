use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
    widgets::{Block, Paragraph},
};

use crate::{
    app::state::{AppState, Overlay, SessionState},
    composer, layout,
    status_line::{StatusInfo, status_line_with_hits},
    terminal::{apply_screen_highlight, set_crash_session_directory},
    transcript::{
        RenderCache, RenderedLineIndex, ViewportSpec, apply_highlight, backgroundable_tool,
        render_viewport,
    },
    ui::{
        HitMap, HitTarget, OverlayInputMetrics, ScrollZone, ScrollbarState, ScrollbarZone,
        render_scrollbar,
    },
    ultracode,
    user_requests::{RequestFocus, draw_covered_notice, draw_request_dock, request_dock_height},
};

use super::{
    chrome, hover,
    overlay::{self, OverlayRenderResult},
    tasks_footer::{draw_tasks_footer, tasks_height},
    waiting_prompts, welcome,
};

#[derive(Default)]
pub struct RenderMetrics {
    pub screen_area: Rect,
    pub transcript_area: Rect,
    pub composer_area: Rect,
    pub composer_scroll_top: usize,
    pub start_line: usize,
    pub total_lines: usize,
    pub clamped_scroll_offset: usize,
    pub line_index: RenderedLineIndex,
    pub overlay_input: Option<OverlayInputMetrics>,
    pub frame_buffer: Option<Buffer>,
    pub hit_map: HitMap,
}

fn register_overlay_hits(hit_map: &mut HitMap, area: Rect, result: &OverlayRenderResult) {
    if !result.manages_scroll_zones {
        let scroll_area = result.screen.map_or(area, |screen| screen.body_area);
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
}

#[cfg(feature = "bundled")]
fn sandbox_status_label(session: &SessionState) -> Option<String> {
    Some(match &session.sandbox_summary {
        Some(summary) => format!("{} {}", rust_i18n::t!("status.sandbox_on"), summary),
        None => rust_i18n::t!("status.sandbox_on").to_string(),
    })
}

#[cfg(not(feature = "bundled"))]
fn sandbox_status_label(_session: &SessionState) -> Option<String> {
    None
}

fn has_backgroundable_running(session: &SessionState) -> bool {
    session.transcript.blocks().iter().any(|block| {
        matches!(
            block,
            crate::transcript::Block::Tool {
                tool_name,
                operation,
                outcome: None,
                ..
            } if backgroundable_tool(tool_name, operation)
        )
    })
}

fn draw_full_screen(
    frame: &mut Frame<'_>,
    state: &AppState,
    active_overlay: &Overlay,
    metrics: &mut RenderMetrics,
) {
    let area = metrics.screen_area;
    let notice_rows = u16::from(!state.user_requests.is_empty()).min(area.height);
    let problem = state.toast.as_ref().filter(|toast| toast.kind.is_problem());
    let problem_rows = problem.map_or(0, |toast| {
        chrome::toast_rows(&toast.text, area.width).min(area.height / 4)
    });
    let screen = Rect {
        height: area.height - notice_rows - problem_rows,
        ..area
    };
    let result = overlay::draw_screen(frame, state, active_overlay, screen, &mut metrics.hit_map);
    metrics.overlay_input = result.input;
    register_overlay_hits(&mut metrics.hit_map, screen, &result);
    draw_covered_notice(
        frame,
        state,
        Rect::new(area.x, screen.bottom(), area.width, notice_rows),
    );
    if let Some(toast) = problem {
        let row = screen.bottom() + notice_rows;
        let problem_area = Rect::new(area.x, row, area.width, problem_rows);
        let covered = chrome::draw_toast(frame, toast, problem_area, &state.theme);
        metrics
            .hit_map
            .push_target(covered, HitTarget::ToastDismiss);
    }
}

pub fn draw(frame: &mut Frame<'_>, state: &AppState, cache: &mut RenderCache) -> RenderMetrics {
    set_crash_session_directory(state.active_session().map(|session| {
        lh_core::api::project_state::session_directory(&state.workspace_root, &session.id)
    }));
    let area = frame.area();
    if state.theme.surface != Color::Reset {
        frame.render_widget(
            Block::default().style(Style::default().bg(state.theme.surface)),
            area,
        );
    }

    let mut metrics = RenderMetrics {
        screen_area: area,
        transcript_area: Rect::default(),
        composer_area: Rect::default(),
        composer_scroll_top: 0,
        start_line: 0,
        total_lines: 0,
        clamped_scroll_offset: 0,
        line_index: RenderedLineIndex::default(),
        overlay_input: None,
        frame_buffer: None,
        hit_map: HitMap::default(),
    };

    if let Some(active_overlay) = state.active_overlay()
        && active_overlay.is_full_screen()
    {
        draw_full_screen(frame, state, active_overlay, &mut metrics);
        metrics.hit_map.keep_only_drawn_parts(frame.buffer_mut());
        hover::apply_hover_highlight(
            frame.buffer_mut(),
            &metrics.hit_map,
            state.hover_target.as_ref(),
            &state.theme,
        );
        metrics.frame_buffer = Some(frame.buffer_mut().clone());
        apply_screen_highlight(frame.buffer_mut(), state.screen_selection.as_ref());
        return metrics;
    }

    let composer_lines = state.active_session().map_or(1, |session| {
        composer::visual_line_count(&session.composer, area.width as usize)
    });
    let dock_lines = overlay::dock_height(
        state.active_overlay(),
        area.width,
        area.height,
        &state.theme,
    )
    .max(request_dock_height(state, area.width, area.height));
    let regions = layout::compute(&layout::LayoutSpec {
        width: area.width,
        height: area.height,
        composer_lines,
        task_rows: state
            .active_session()
            .map_or(0, |session| tasks_height(state, session, area.width)),
        toast_rows: state
            .toast
            .as_ref()
            .map_or(0, |toast| chrome::toast_rows(&toast.text, area.width)),
        dock_lines,
        waiting_prompt_rows: state.active_session().map_or(0, waiting_prompts::row_count),
    });
    metrics.transcript_area = regions.transcript;
    metrics.composer_area = regions.composer;
    register_layout_selection_regions(&mut metrics.hit_map, &regions);
    chrome::draw_header(frame, state, regions.header);
    if let Some(rule) = regions.header_rule {
        chrome::draw_hairline(frame, rule, &state.theme, false);
    }
    if let Some(session) = state.active_session() {
        draw_session_body(frame, state, session, &regions, cache, &mut metrics);
    }
    metrics.hit_map.keep_only_drawn_parts(frame.buffer_mut());
    hover::apply_hover_highlight(
        frame.buffer_mut(),
        &metrics.hit_map,
        state.hover_target.as_ref(),
        &state.theme,
    );
    metrics.frame_buffer = Some(frame.buffer_mut().clone());
    apply_screen_highlight(frame.buffer_mut(), state.screen_selection.as_ref());
    metrics
}

fn register_layout_selection_regions(hit_map: &mut HitMap, regions: &layout::Layout) {
    hit_map.push_selection_region(regions.header);
    if let Some(rule) = regions.header_rule {
        hit_map.push_selection_region(rule);
    }
    hit_map.push_selection_region(regions.transcript);
    if let Some(waiting) = regions.waiting_prompts {
        hit_map.push_selection_region(waiting);
    }
    if let Some(dock) = regions.dock {
        hit_map.push_selection_region(dock);
    }
    if let Some(toast) = regions.toast {
        hit_map.push_selection_region(toast);
    }
    if let Some(rule) = regions.composer_top_rule {
        hit_map.push_selection_region(rule);
    }
    hit_map.push_selection_region(regions.composer);
    if let Some(rule) = regions.composer_bottom_rule {
        hit_map.push_selection_region(rule);
    }
    hit_map.push_selection_region(regions.status);
    if let Some(tasks) = regions.tasks {
        hit_map.push_selection_region(tasks);
    }
}

fn draw_session_body(
    frame: &mut Frame<'_>,
    state: &AppState,
    session: &SessionState,
    regions: &layout::Layout,
    cache: &mut RenderCache,
    metrics: &mut RenderMetrics,
) {
    if session.opening {
        welcome::draw_opening(frame, state, regions.transcript);
    } else if session.transcript.is_empty() {
        welcome::draw_welcome(frame, state, regions.transcript, &mut metrics.hit_map);
    } else {
        draw_transcript(frame, state, session, regions.transcript, cache, metrics);
    }
    if let Some(area) = regions.waiting_prompts {
        waiting_prompts::draw(frame, session, area, &state.theme);
    }
    if let Some(dock_area) = regions.dock {
        let hit_map = &mut metrics.hit_map;
        metrics.overlay_input = match state.active_overlay() {
            Some(Overlay::ModelEffort(picker)) => {
                overlay::draw_model_dock(frame, state, picker, dock_area, hit_map)
            }
            _ => draw_request_dock(frame, state, dock_area, hit_map),
        };
    }
    if let (Some(toast_area), Some(toast)) = (regions.toast, &state.toast) {
        let covered = chrome::draw_toast(frame, toast, toast_area, &state.theme);
        metrics
            .hit_map
            .push_target(covered, HitTarget::ToastDismiss);
    }
    draw_composer(frame, state, session, regions, metrics);
    draw_status_bar(frame, state, session, regions.status, metrics);
    if let Some(menu) = &session.menu
        && !state.has_overlay()
    {
        composer::draw_menu(frame, menu, regions.composer, state, &mut metrics.hit_map);
    }
    if let Some(tasks_area) = regions.tasks {
        draw_tasks_footer(frame, state, session, tasks_area, &mut metrics.hit_map);
    }
}

fn draw_transcript(
    frame: &mut Frame<'_>,
    state: &AppState,
    session: &SessionState,
    area: Rect,
    cache: &mut RenderCache,
    metrics: &mut RenderMetrics,
) {
    let viewport_height = area.height as usize;
    let render_width = area.width.saturating_sub(1).max(1) as usize;
    let viewport = render_viewport(
        &ViewportSpec {
            transcript: &session.transcript,
            width: render_width,
            height: viewport_height,
            brief_mode: state.brief_mode,
            theme: &state.theme,
            tick: state.tick,
        },
        cache,
    );
    let styled_lines = apply_highlight(
        &viewport.lines,
        viewport.start_line,
        state.drag_selection.as_ref(),
        &state.theme,
    );
    let text_area = Rect::new(
        area.x,
        area.y,
        render_width.min(u16::MAX as usize) as u16,
        area.height,
    );
    frame.render_widget(Paragraph::new(styled_lines), text_area);
    metrics.start_line = viewport.start_line;
    metrics.total_lines = viewport.total_lines;
    metrics.clamped_scroll_offset = viewport.clamped_offset;
    let end_line = viewport.start_line + viewport.lines.len();
    for (absolute_row, block_index) in &viewport.toggleable_rows {
        if *absolute_row >= viewport.start_line && *absolute_row < end_line {
            let row = area.y + (*absolute_row - viewport.start_line) as u16;
            metrics.hit_map.push_target(
                Rect::new(area.x, row, text_area.width, 1),
                HitTarget::TranscriptToggleBlock(*block_index),
            );
        }
    }
    metrics.line_index = viewport.line_index;
    metrics
        .hit_map
        .push_scroll_zone(area, ScrollZone::Transcript);
    if viewport.total_lines > viewport_height
        && let Some(scrollbar) = render_scrollbar(
            frame,
            area,
            ScrollbarState {
                total_items: viewport.total_lines,
                viewport_items: viewport_height,
                offset: viewport.start_line,
            },
            &state.theme,
            state.active_scrollbar_drag == Some(ScrollbarZone::Transcript),
        )
    {
        metrics
            .hit_map
            .push_scrollbar(ScrollbarZone::Transcript, scrollbar, viewport_height);
    }
}

fn draw_composer(
    frame: &mut Frame<'_>,
    state: &AppState,
    session: &SessionState,
    regions: &layout::Layout,
    metrics: &mut RenderMetrics,
) {
    let request_focus = state.request_focus(crate::engine::unix_ms());
    let composer_focused = !state.has_overlay()
        && !state.footer.focused
        && matches!(request_focus, None | Some(RequestFocus::Elsewhere));
    if let Some(rule) = regions.composer_top_rule {
        chrome::draw_composer_top_rule(
            frame,
            rule,
            &state.theme,
            composer_focused,
            metrics.clamped_scroll_offset,
            &mut metrics.hit_map,
        );
    } else if metrics.clamped_scroll_offset > 0 {
        chrome::draw_scroll_bottom_button_overlay(
            frame,
            regions.transcript,
            &state.theme,
            metrics.clamped_scroll_offset,
            &mut metrics.hit_map,
        );
    }
    let placeholder = if session.read_only {
        Some(rust_i18n::t!(crate::strings::PLACEHOLDER_READONLY).to_string())
    } else if session.transcript.is_empty() {
        Some(rust_i18n::t!(crate::strings::PLACEHOLDER_EMPTY).to_string())
    } else {
        None
    };
    metrics
        .hit_map
        .push_target(regions.composer, HitTarget::Composer);
    let rendered = composer::render_editor(
        &session.composer,
        regions.composer.width as usize,
        regions.composer.height as usize,
        &composer::ComposerLook {
            theme: &state.theme,
            focused: composer_focused,
            placeholder: placeholder.as_deref(),
            highlighted: &ultracode::highlighted_words(&session.composer, state.ultracode_keyword),
        },
    );
    metrics.composer_scroll_top = rendered.scroll_top;
    frame.render_widget(Paragraph::new(rendered.lines), regions.composer);
    if composer_focused && regions.composer.width > 0 && regions.composer.height > 0 {
        let cx = regions.composer.x + rendered.cursor_col;
        let cy = regions.composer.y + rendered.cursor_row;
        if cx < metrics.screen_area.width && cy < metrics.screen_area.height {
            frame.set_cursor_position((cx, cy));
        }
    }
    if let Some(rule) = regions.composer_bottom_rule {
        chrome::draw_hairline(frame, rule, &state.theme, composer_focused);
        if composer_focused
            && let Some(hint) =
                ultracode::word_at_cursor_hint(&session.composer, state.ultracode_keyword)
        {
            chrome::draw_hint_on_hairline(frame, rule, &state.theme, &hint);
        }
    }
}

fn draw_status_bar(
    frame: &mut Frame<'_>,
    state: &AppState,
    session: &SessionState,
    status_area: Rect,
    metrics: &mut RenderMetrics,
) {
    let info = StatusInfo {
        mode: state.mode.clone(),
        model: session.model.clone(),
        effort: crate::models::effort_name(state.thinking, &session.effort_levels)
            .unwrap_or_default(),
        generation_rate: session.generation.rate(),
        running: session.is_working() || state.is_running_child(&session.id),
        stoppable: session.is_working(),
        backgroundable_running: has_backgroundable_running(session),
        elapsed_ms: session
            .turn_started_ms
            .map(|start| crate::engine::now_ms().0.saturating_sub(start).max(0) as u64),
        next_try_in_seconds: session.seconds_until_next_try(crate::engine::now_ms()),
        waiting_for_user: !state.user_requests.is_empty(),
        goal_turns: session
            .active_goal
            .as_ref()
            .map(|goal| (goal.turns, goal.limits.turns)),
        sandbox: sandbox_status_label(session),
        brief_mode: state.brief_mode,
        tick: state.tick,
        ctx_used: session.ctx_used,
        ctx_window: session.ctx_window,
        cache_hit: session.last_cache_hit,
        has_request: session.has_request,
    };
    let rendered_status = status_line_with_hits(&info, status_area.width as usize, &state.theme);
    for (start_col, end_col, target) in rendered_status.hits {
        metrics.hit_map.push_target(
            Rect::new(
                status_area.x.saturating_add(start_col),
                status_area.y,
                end_col.saturating_sub(start_col),
                1,
            ),
            target,
        );
    }
    frame.render_widget(Paragraph::new(rendered_status.line), status_area);
}
