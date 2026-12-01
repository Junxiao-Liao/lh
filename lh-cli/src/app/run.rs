use std::time::{Duration, Instant};

use lh_core::WriteScope;
use ratatui::{Terminal, backend::Backend};
use tokio::sync::mpsc;

use super::{
    background,
    effect::Effect,
    state::*,
    update::{Event, update},
};
use crate::{
    config,
    engine::now_ms,
    login, notifications,
    render::{self, RenderMetrics},
    sessions,
    startup::Handles,
    terminal::{self, Input, MouseAction, MouseInput, ScreenSelection, extract_screen_text},
    theme,
    transcript::{Block, DragSelection, RenderCache, extract_markdown},
    ui::{HitTarget, ScrollZone, ScrollbarZone},
};

const PAGE_SIZE: std::num::NonZeroU16 = match std::num::NonZeroU16::new(200) {
    Some(value) => value,
    None => std::num::NonZeroU16::MIN,
};
const MAX_EVENT_BATCH: usize = 64;

#[derive(Default)]
struct EventOutcome {
    needs_redraw: bool,
    layout_dirty: bool,
    stop_batch: bool,
}

#[derive(Default)]
struct PointerState {
    press_origin: Option<(u16, u16)>,
    pending_target: Option<HitTarget>,
    scrollbar_drag: Option<(ScrollbarZone, u16)>,
    dragged: bool,
    last_click: Option<(Instant, HitTarget)>,
    last_transcript_click: Option<(Instant, usize, usize, usize)>,
}

#[allow(clippy::too_many_arguments)]
pub async fn run<B: Backend>(
    terminal: &mut Terminal<B>,
    mut state: AppState,
    mut handles: Handles,
    mut input_rx: mpsc::UnboundedReceiver<Input>,
    mut engine_rx: mpsc::UnboundedReceiver<EngineMessage>,
    resume: Option<crate::ext::ResumeTarget>,
    initial_prompt: Option<String>,
    mut on_mouse_capture: impl FnMut(bool),
) -> Result<(), String> {
    let has_resume = resume.is_some();
    if let Some(target) = resume {
        apply_startup_resume(target, &mut state, &mut handles).await;
    }
    let has_prompt = initial_prompt
        .as_deref()
        .is_some_and(|prompt| !prompt.trim().is_empty());
    if let Some(prompt) = initial_prompt
        && !prompt.trim().is_empty()
    {
        if let Some(session) = state.active_session_mut() {
            session.composer.set_text(&prompt);
        }
        let effects = super::update::submit_composer(&mut state);
        execute(effects, &mut state, &mut handles, &mut on_mouse_capture).await;
    }
    if !has_resume && !has_prompt {
        let has_connected_provider = state.providers.iter().any(|provider| provider.configured);
        let has_model = handles.default_model.is_some();
        if crate::onboarding::needs_initial_setup(has_connected_provider, has_model) {
            let mut flow =
                crate::onboarding::OnboardingFlow::first_run(has_connected_provider, has_model);
            let effects = super::overlay_input::maybe_load_onboarding_step_models(&state, &mut flow);
            state.overlay = Some(Overlay::Onboarding(Box::new(flow)));
            execute(effects, &mut state, &mut handles, &mut on_mouse_capture).await;
        }
    }

    let mut cache = RenderCache::new();
    let mut active_tick = tokio::time::interval(Duration::from_millis(120));
    let mut idle_tick = tokio::time::interval(Duration::from_millis(1000));
    let mut needs_redraw = true;
    let mut last_metrics: Option<RenderMetrics> = None;
    let mut pointer = PointerState::default();
    let mut deferred_event: Option<Event> = None;

    while state.running {
        if needs_redraw {
            let mut metrics_slot = None;
            terminal
                .draw(|frame| {
                    metrics_slot = Some(render::draw(frame, &state, &mut cache));
                })
                .map_err(|error| error.to_string())?;
            if let Some(metrics) = metrics_slot {
                if let Some(session) = state.active_session_mut() {
                    session
                        .transcript
                        .clamp_scroll(metrics.total_lines, metrics.transcript_area.height as usize);
                }
                let max_overlay_scroll = metrics
                    .hit_map
                    .scrollbar_for_zone(ScrollbarZone::OverlayPrimary)
                    .map(|(scrollbar, _)| scrollbar.max_offset)
                    .unwrap_or(0);
                crate::app::overlay_input::clamp_overlay_primary_scroll(
                    &mut state,
                    max_overlay_scroll,
                );
                last_metrics = Some(metrics);
            }
            needs_redraw = false;
        }

        let is_busy = state.toast.is_some()
            || state
                .active_session()
                .is_some_and(|session| session.running_turn);

        let event = if let Some(event) = deferred_event.take() {
            event
        } else {
            tokio::select! {
                Some(input) = input_rx.recv() => Event::Input(input),
                Some(message) = engine_rx.recv() => Event::Engine(message),
                _ = active_tick.tick(), if is_busy => Event::Tick,
                _ = idle_tick.tick(), if !is_busy => Event::Tick,
            }
        };

        let first = process_event(
            terminal,
            &mut cache,
            event,
            &mut state,
            &mut handles,
            &last_metrics,
            &mut pointer,
            &mut on_mouse_capture,
            is_busy,
        )
        .await;
        needs_redraw |= first.needs_redraw;
        let mut layout_dirty = first.layout_dirty;
        let mut stop_batch = first.stop_batch;
        let mut batch_len = 1;

        while state.running && !stop_batch && batch_len < MAX_EVENT_BATCH {
            let next = input_rx
                .try_recv()
                .ok()
                .map(Event::Input)
                .or_else(|| engine_rx.try_recv().ok().map(Event::Engine));
            let Some(next) = next else {
                break;
            };
            if layout_dirty && matches!(next, Event::Input(Input::Mouse(_))) {
                deferred_event = Some(next);
                break;
            }
            batch_len += 1;
            let outcome = process_event(
                terminal,
                &mut cache,
                next,
                &mut state,
                &mut handles,
                &last_metrics,
                &mut pointer,
                &mut on_mouse_capture,
                is_busy,
            )
            .await;
            needs_redraw |= outcome.needs_redraw;
            layout_dirty |= outcome.layout_dirty;
            stop_batch |= outcome.stop_batch;
        }
    }
    for bridge in handles.bridges.values() {
        bridge.close().await;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn process_event<B: Backend>(
    terminal: &mut Terminal<B>,
    cache: &mut RenderCache,
    event: Event,
    state: &mut AppState,
    handles: &mut Handles,
    last_metrics: &Option<RenderMetrics>,
    pointer: &mut PointerState,
    on_mouse_capture: &mut impl FnMut(bool),
    is_busy: bool,
) -> EventOutcome {
    let mut outcome = EventOutcome::default();

    if let Event::Input(Input::Mouse(mouse)) = &event {
        if mouse.action == MouseAction::Move {
            let target = last_metrics
                .as_ref()
                .and_then(|metrics| metrics.hit_map.hit_test(mouse.column, mouse.row))
                .cloned();
            if state.hover_target != target {
                state.hover_target = target;
                outcome.needs_redraw = true;
            }
            return outcome;
        }
        if matches!(mouse.action, MouseAction::ScrollUp | MouseAction::ScrollDown) {
            let zone = last_metrics
                .as_ref()
                .and_then(|metrics| metrics.hit_map.scroll_zone_at(mouse.column, mouse.row));
            let scrollbar_zone = match zone {
                Some(ScrollZone::ConfigRail) => Some(ScrollbarZone::ConfigRail),
                Some(ScrollZone::ConfigBody) => Some(ScrollbarZone::ConfigBody),
                Some(ScrollZone::ConfigModelList) => Some(ScrollbarZone::ConfigModelList),
                Some(ScrollZone::CompletionMenu) => Some(ScrollbarZone::CompletionMenu),
                Some(ScrollZone::TasksFooter) => Some(ScrollbarZone::TasksFooter),
                Some(ScrollZone::OverlayList) => Some(ScrollbarZone::OverlayList),
                Some(ScrollZone::OverlayPrimary) => Some(ScrollbarZone::OverlayPrimary),
                _ => None,
            };
            if let Some(scrollbar_zone) = scrollbar_zone {
                if let Some((bar, _)) = last_metrics
                    .as_ref()
                    .and_then(|metrics| metrics.hit_map.scrollbar_for_zone(scrollbar_zone))
                {
                    let up = mouse.action == MouseAction::ScrollUp;
                    let offset = if up {
                        bar.offset.saturating_sub(3)
                    } else {
                        bar.offset.saturating_add(3).min(bar.max_offset)
                    };
                    let effects = update(
                        state,
                        Event::ScrollbarSet {
                            zone: scrollbar_zone,
                            offset,
                            max_offset: bar.max_offset,
                        },
                    );
                    let force_clear = effects
                        .iter()
                        .any(|effect| matches!(effect, Effect::Redraw));
                    if force_clear {
                        cache.clear();
                        let _ = terminal.clear();
                    }
                    execute(effects, state, handles, on_mouse_capture).await;
                    outcome.layout_dirty = true;
                    outcome.stop_batch = force_clear;
                }
                outcome.needs_redraw = true;
                outcome.stop_batch |= !state.running;
                return outcome;
            }
            let effects = update(
                state,
                Event::MouseScroll {
                    zone,
                    up: mouse.action == MouseAction::ScrollUp,
                },
            );
            let force_clear = effects
                .iter()
                .any(|effect| matches!(effect, Effect::Redraw));
            if force_clear {
                cache.clear();
                let _ = terminal.clear();
            }
            execute(effects, state, handles, on_mouse_capture).await;
            outcome.needs_redraw = true;
            outcome.layout_dirty = true;
            outcome.stop_batch = force_clear || !state.running;
            return outcome;
        }
        if matches!(mouse.action, MouseAction::Down | MouseAction::Drag | MouseAction::Up)
            && let Some(metrics) = last_metrics
        {
            let (events, copy_effect) = handle_pointer(state, *mouse, metrics, pointer);
            outcome.layout_dirty = events.iter().any(|event| {
                matches!(
                    event,
                    Event::MouseScroll { .. } | Event::ScrollbarSet { .. } | Event::MouseClick { .. }
                )
            });
            let mut effects = Vec::new();
            for pointer_event in events {
                effects.extend(update(state, pointer_event));
            }
            if let Some(effect) = copy_effect {
                effects.push(effect);
            }
            let force_clear = effects
                .iter()
                .any(|effect| matches!(effect, Effect::Redraw));
            if force_clear {
                cache.clear();
                let _ = terminal.clear();
            }
            execute(effects, state, handles, on_mouse_capture).await;
            outcome.stop_batch = force_clear;
        }
        outcome.needs_redraw = true;
        outcome.stop_batch |= !state.running;
        return outcome;
    }

    if let Event::Engine(EngineMessage::SessionOpened(opened)) = event {
        let SessionOpened { id, result, after } = *opened;
        finish_session_open(id, result, after, state, handles, on_mouse_capture).await;
        outcome.needs_redraw = true;
        outcome.layout_dirty = true;
        outcome.stop_batch = !state.running;
        return outcome;
    }

    let had_toast = state.toast.is_some();
    let is_tick = matches!(event, Event::Tick);
    let effects = update(state, event);
    let force_clear = effects
        .iter()
        .any(|effect| matches!(effect, Effect::Redraw));
    if force_clear {
        cache.clear();
        let _ = terminal.clear();
    }
    execute(effects, state, handles, on_mouse_capture).await;

    if !is_tick || is_busy || had_toast != state.toast.is_some() {
        outcome.needs_redraw = true;
        outcome.layout_dirty = true;
    }
    outcome.stop_batch = force_clear || !state.running;
    outcome
}

fn handle_pointer(
    state: &mut AppState,
    mouse: MouseInput,
    metrics: &RenderMetrics,
    pointer: &mut PointerState,
) -> (Vec<Event>, Option<Effect>) {
    match mouse.action {
        MouseAction::Down => pointer_down(state, mouse, metrics, pointer),
        MouseAction::Drag => pointer_drag(state, mouse, metrics, pointer),
        MouseAction::Up => pointer_up(state, mouse, metrics, pointer),
        _ => (Vec::new(), None),
    }
}

fn pointer_down(
    state: &mut AppState,
    mouse: MouseInput,
    metrics: &RenderMetrics,
    pointer: &mut PointerState,
) -> (Vec<Event>, Option<Effect>) {
    pointer.press_origin = Some((mouse.column, mouse.row));
    pointer.pending_target = None;
    pointer.dragged = false;

    if let Some((zone, scrollbar, viewport_items)) =
        metrics.hit_map.scrollbar_at(mouse.column, mouse.row)
    {
        if scrollbar.is_on_thumb(mouse.row) {
            pointer.scrollbar_drag = Some((zone, mouse.row.saturating_sub(scrollbar.thumb_top)));
            state.active_scrollbar_drag = Some(zone);
            state.drag_selection = None;
            state.screen_selection = None;
        } else {
            let current = scrollbar.offset;
            let offset = scrollbar.page_offset_for_track_click(mouse.row, current, viewport_items);
            return (
                vec![Event::ScrollbarSet {
                    zone,
                    offset,
                    max_offset: scrollbar.max_offset,
                }],
                None,
            );
        }
        return (Vec::new(), None);
    }

    match metrics.hit_map.hit_test(mouse.column, mouse.row) {
        Some(HitTarget::InlineInput(input)) => {
            if let (Some(overlay), input) = (&mut state.overlay, *input)
                && mouse.row == input.row
                && mouse.column >= input.start_col
            {
                if let Overlay::Tree(tree) = overlay {
                    tree.search_active = true;
                }
                if let Some(editor) = super::overlay_input::active_overlay_editor_mut(overlay) {
                    let rel_col = (mouse.column - input.start_col) as usize;
                    let offset = crate::composer::inline_cursor_at(
                        editor,
                        input.masked,
                        input.inner_width,
                        input.prefix_cols,
                        rel_col,
                    );
                    editor.set_cursor(0, offset);
                }
            }
            state.drag_selection = None;
            state.screen_selection = None;
        }
        Some(HitTarget::Composer) => {
            state.footer.exit();
            let composer = metrics.composer_area;
            if let Some(session) = state.active_session_mut()
                && mouse.row >= composer.y
                && mouse.row < composer.y + composer.height
                && mouse.column >= composer.x
                && mouse.column < composer.x + composer.width
            {
                let rel_row = (mouse.row - composer.y) as usize;
                let rel_col = (mouse.column - composer.x) as usize;
                let (line, col) = crate::composer::composer_cursor_at(
                    &session.composer,
                    composer.width as usize,
                    metrics.composer_scroll_top,
                    rel_row,
                    rel_col,
                );
                session.composer.set_cursor(line, col);
            }
            state.drag_selection = None;
            state.screen_selection = None;
        }
        Some(target) => {
            pointer.pending_target = Some(target.clone());
            state.drag_selection = None;
            state.screen_selection = None;
        }
        None => {
            state.drag_selection = None;
            state.screen_selection = None;
        }
    }
    (Vec::new(), None)
}

fn pointer_drag(
    state: &mut AppState,
    mouse: MouseInput,
    metrics: &RenderMetrics,
    pointer: &mut PointerState,
) -> (Vec<Event>, Option<Effect>) {
    if let Some((zone, grab_offset)) = pointer.scrollbar_drag {
        if let Some((scrollbar, _)) = metrics.hit_map.scrollbar_for_zone(zone) {
            let offset = scrollbar.offset_for_row(mouse.row, grab_offset);
            return (
                vec![Event::ScrollbarSet {
                    zone,
                    offset,
                    max_offset: scrollbar.max_offset,
                }],
                None,
            );
        }
        return (Vec::new(), None);
    }

    let Some(origin) = pointer.press_origin else {
        return (Vec::new(), None);
    };
    if origin == (mouse.column, mouse.row) && !pointer.dragged {
        return (Vec::new(), None);
    }
    pointer.dragged = true;
    pointer.pending_target = None;
    if state.drag_selection.is_none() && state.screen_selection.is_none() {
        if point_in_transcript(origin.0, origin.1, metrics) {
            let (line, col) = transcript_position(origin.0, origin.1, metrics);
            state.drag_selection = Some(DragSelection::start(line, col));
        } else {
            state.screen_selection = Some(ScreenSelection::start(origin.1, origin.0));
        }
    }
    update_selection_position(state, mouse.column, mouse.row, metrics, false);
    (Vec::new(), None)
}

fn pointer_up(
    state: &mut AppState,
    mouse: MouseInput,
    metrics: &RenderMetrics,
    pointer: &mut PointerState,
) -> (Vec<Event>, Option<Effect>) {
    if pointer.scrollbar_drag.take().is_some() {
        state.active_scrollbar_drag = None;
        pointer.press_origin = None;
        pointer.dragged = false;
        pointer.pending_target = None;
        return (Vec::new(), None);
    }

    let mut copy_effect = None;
    if pointer.dragged {
        update_selection_position(state, mouse.column, mouse.row, metrics, true);
        if let Some(selection) = state.drag_selection
            && let Some(markdown) = extract_markdown(&metrics.all_lines, &selection)
                .map(|text| crate::transcript::trim_copied_edges(&text))
                .filter(|text| !text.is_empty())
        {
            copy_effect = Some(copy_selection_effect(state, markdown));
        } else if let Some(selection) = state.screen_selection
            && let Some(text) = extract_screen_text(&metrics.frame_buffer, &selection)
                .map(|text| crate::transcript::trim_copied_edges(&text))
                .filter(|text| !text.is_empty())
        {
            copy_effect = Some(copy_selection_effect(state, text));
        }
    } else if let Some(pending) = pointer.pending_target.take() {
        state.drag_selection = None;
        state.screen_selection = None;
        pointer.last_transcript_click = None;
        if metrics.hit_map.hit_test(mouse.column, mouse.row) == Some(&pending) {
            let now = Instant::now();
            let is_double = pointer
                .last_click
                .as_ref()
                .is_some_and(|(when, target)| {
                    target == &pending && now.duration_since(*when) <= Duration::from_millis(400)
                });
            pointer.press_origin = None;
            pointer.dragged = false;
            pointer.last_click = if is_double {
                None
            } else {
                Some((now, pending.clone()))
            };
            return (
                vec![Event::MouseClick {
                    target: pending,
                    is_double,
                }],
                None,
            );
        }
    } else if point_in_transcript(mouse.column, mouse.row, metrics) {
        let (line, column) = transcript_position(mouse.column, mouse.row, metrics);
        let now = Instant::now();
        let count = pointer
            .last_transcript_click
            .as_ref()
            .filter(|(when, last_line, last_column, _)| {
                now.duration_since(*when) <= Duration::from_millis(400)
                    && *last_line == line
                    && last_column.abs_diff(column) <= 1
            })
            .map(|(_, _, _, count)| (*count + 1).min(3))
            .unwrap_or(1);
        pointer.last_transcript_click = Some((now, line, column, count));
        if count >= 2
            && let Some(rendered) = metrics.all_lines.get(line)
            && let Some((start, end)) = if count == 2 {
                crate::transcript::word_selection(rendered, column)
            } else {
                crate::transcript::line_selection(rendered)
            }
        {
            let mut selection = DragSelection::start(line, start);
            selection.finish(line, end);
            state.drag_selection = Some(selection);
            state.screen_selection = None;
            if let Some(markdown) = extract_markdown(&metrics.all_lines, &selection)
                .map(|text| crate::transcript::trim_copied_edges(&text))
                .filter(|text| !text.is_empty())
            {
                copy_effect = Some(copy_selection_effect(state, markdown));
            }
        }
    }

    pointer.press_origin = None;
    pointer.dragged = false;
    (Vec::new(), copy_effect)
}

fn copy_selection_effect(state: &mut AppState, text: String) -> Effect {
    let lines = text.lines().count().max(1);
    let chars = text.chars().count();
    state.set_toast(
        format!("copied selection ({lines} lines, {chars} chars)"),
        ToastKind::Success,
    );
    Effect::Copy { text }
}

fn point_in_transcript(col: u16, row: u16, metrics: &RenderMetrics) -> bool {
    let area = metrics.transcript_area;
    area.height > 0
        && !metrics.all_lines.is_empty()
        && row >= area.y
        && row < area.y + area.height
        && col >= area.x
        && col < area.x + area.width
}

fn transcript_position(col: u16, row: u16, metrics: &RenderMetrics) -> (usize, usize) {
    let area = metrics.transcript_area;
    let clamped_row = row.clamp(area.y, area.y + area.height.saturating_sub(1));
    let clamped_col = col.clamp(area.x, area.x + area.width.saturating_sub(1));
    let rel_row = clamped_row.saturating_sub(area.y) as usize;
    let abs_line = (metrics.start_line + rel_row).min(metrics.all_lines.len().saturating_sub(1));
    (abs_line, clamped_col.saturating_sub(area.x) as usize)
}

fn update_selection_position(
    state: &mut AppState,
    col: u16,
    row: u16,
    metrics: &RenderMetrics,
    finish: bool,
) {
    if state.drag_selection.is_some() && !metrics.all_lines.is_empty() {
        let (line, column) = transcript_position(col, row, metrics);
        if let Some(selection) = state.drag_selection.as_mut() {
            if finish {
                selection.finish(line, column);
            } else {
                selection.update(line, column);
            }
        }
    } else if let Some(selection) = state.screen_selection.as_mut() {
        if finish {
            selection.finish(row, col);
        } else {
            selection.update(row, col);
        }
    }
}

async fn apply_startup_resume(
    target: crate::ext::ResumeTarget,
    state: &mut AppState,
    handles: &mut Handles,
) {
    match target {
        crate::ext::ResumeTarget::Picker => {
            let listings = sessions::load(&handles.workspace_root).await;
            state.overlay = Some(Overlay::SessionPicker(sessions::SessionPicker::new(
                listings,
            )));
        }
        crate::ext::ResumeTarget::Last => {
            let listings = sessions::load(&handles.workspace_root).await;
            match listings.first() {
                Some(listing) => {
                    let mut noop = |_| {};
                    execute_one(
                        Effect::OpenSession {
                            id: listing.id.as_str().to_owned(),
                        },
                        state,
                        handles,
                        &mut noop,
                    )
                    .await;
                }
                None => {
                    state.set_toast(rust_i18n::t!("app.no_sessions_to_resume"), ToastKind::Info);
                }
            }
        }
        crate::ext::ResumeTarget::Session(id) => {
            let mut noop = |_| {};
            execute_one(Effect::OpenSession { id }, state, handles, &mut noop).await;
        }
    }
}

async fn finish_session_open(
    id: String,
    result: Result<crate::engine::SessionBridge, String>,
    after: PendingSessionAction,
    state: &mut AppState,
    handles: &mut Handles,
    on_mouse_capture: &mut impl FnMut(bool),
) {
    match result {
        Ok(bridge) => {
            handles.bridges.insert(id.clone(), bridge);
            let follow_up = match after {
                PendingSessionAction::Submit { text } => Effect::Submit { session: id, text },
                PendingSessionAction::OpenHistory => Effect::OpenSession { id },
                PendingSessionAction::LoadMemoryPresence => {
                    Effect::LoadMemoryPresence { session: id }
                }
                PendingSessionAction::SideRequest { question, cancel } => Effect::SideRequest {
                    session: id,
                    question,
                    cancel,
                },
                PendingSessionAction::RunSubtask {
                    backend,
                    agent,
                    task,
                } => Effect::RunSubtask {
                    session: id,
                    backend,
                    agent,
                    task,
                },
                PendingSessionAction::RunWorkflow {
                    name,
                    path,
                    origin,
                    arguments,
                } => Effect::RunWorkflow {
                    session: id,
                    name,
                    path,
                    origin,
                    arguments,
                },
                PendingSessionAction::RunResearch { launch } => Effect::RunResearch {
                    session: id,
                    launch,
                },
                PendingSessionAction::Reloaded => return,
            };
            Box::pin(execute_one(follow_up, state, handles, on_mouse_capture)).await;
        }
        Err(error) => match after {
            PendingSessionAction::OpenHistory => match open_read_only(handles, &id).await {
                Ok((blocks, model)) => {
                    let _ = handles.engine_tx.send(EngineMessage::ReadOnlyLoaded {
                        session: id,
                        blocks,
                        model,
                    });
                }
                Err(_) => state.set_toast(error, ToastKind::Error),
            },
            PendingSessionAction::LoadMemoryPresence => {
                state.set_toast(error, ToastKind::Error);
                state.study = crate::modes::StudyPhase::Idle;
            }
            PendingSessionAction::SideRequest { .. } => {
                let _ = handles.engine_tx.send(EngineMessage::BtwFinished {
                    session: id,
                    result: Err(error),
                });
            }
            PendingSessionAction::Submit { text } => {
                let _ = handles.engine_tx.send(EngineMessage::SubmitFailed {
                    session: id,
                    text,
                    error,
                });
            }
            PendingSessionAction::RunSubtask { .. }
            | PendingSessionAction::RunWorkflow { .. }
            | PendingSessionAction::RunResearch { .. }
            | PendingSessionAction::Reloaded => {
                state.set_toast(error, ToastKind::Error);
            }
        },
    }
}

fn spawn_session_open(
    id: &str,
    after: PendingSessionAction,
    handles: &Handles,
) -> Result<(), String> {
    let pending = handles.prepare_open_session(id)?;
    let open_id = id.to_owned();
    tokio::spawn(async move {
        let result = crate::engine::SessionBridge::open(
            &pending.workspace_root,
            pending.project,
            &pending.session_id,
            pending.capabilities,
            pending.engine_tx.clone(),
        )
        .await;
        let _ = pending
            .engine_tx
            .send(EngineMessage::SessionOpened(Box::new(SessionOpened {
                id: open_id,
                result,
                after,
            })));
    });
    Ok(())
}

async fn execute(
    effects: Vec<Effect>,
    state: &mut AppState,
    handles: &mut Handles,
    on_mouse_capture: &mut impl FnMut(bool),
) {
    for effect in effects {
        execute_one(effect, state, handles, on_mouse_capture).await;
    }
}

async fn execute_one(
    effect: Effect,
    state: &mut AppState,
    handles: &mut Handles,
    on_mouse_capture: &mut impl FnMut(bool),
) {
    match effect {
        Effect::Submit { session, text } => {
            if !handles.bridges.contains_key(&session) {
                if let Err(error) = spawn_session_open(
                    &session,
                    PendingSessionAction::Submit { text: text.clone() },
                    handles,
                ) {
                    let _ = handles.engine_tx.send(EngineMessage::SubmitFailed {
                        session,
                        text,
                        error,
                    });
                }
                return;
            }
            if let Some(bridge) = handles.bridges.get(&session) {
                if let Some(session_state) = state.sessions.get_mut(&session) {
                    session_state.turn_started_ms = Some(now_ms().0);
                }
                if let Err(error) = bridge.submit(&text).await {
                    let _ = handles.engine_tx.send(EngineMessage::SubmitFailed {
                        session,
                        text,
                        error,
                    });
                }
            }
        }
        Effect::Interrupt { session } => {
            if let Some(bridge) = handles.bridges.get(&session) {
                bridge.interrupt();
            }
        }
        Effect::OpenSession { id } => {
            if !handles.bridges.contains_key(&id) {
                if let Err(error) =
                    spawn_session_open(&id, PendingSessionAction::OpenHistory, handles)
                {
                    match open_read_only(handles, &id).await {
                        Ok((blocks, model)) => {
                            let _ = handles.engine_tx.send(EngineMessage::ReadOnlyLoaded {
                                session: id,
                                blocks,
                                model,
                            });
                        }
                        Err(_) => state.set_toast(error, ToastKind::Error),
                    }
                }
                return;
            }
            let blocks = match handles.bridges.get(&id) {
                Some(bridge) => background::load_history_blocks(bridge.runner()).await,
                None => Vec::new(),
            };
            let title = blocks
                .iter()
                .find_map(|block| match block {
                    Block::User { text } => {
                        let display = crate::skills::display_text(text);
                        let first = display.lines().next().unwrap_or("").trim();
                        if first.chars().count() <= 32 {
                            Some(first.to_owned())
                        } else {
                            let prefix: String = first.chars().take(31).collect();
                            Some(format!("{prefix}…"))
                        }
                    }
                    _ => None,
                })
                .unwrap_or_default();
            let model = handles
                .default_model
                .clone()
                .unwrap_or_else(|| "no model".to_owned());
            let session_state = state
                .sessions
                .entry(id.clone())
                .or_insert_with(|| SessionState::new(&id, &model));
            session_state.transcript =
                crate::transcript::Transcript::new(crate::transcript::DEFAULT_BLOCK_LIMIT);
            for block in blocks {
                session_state.transcript.push(block);
            }
            if let Some(bridge) = handles.bridges.get(&id) {
                let plan = bridge.runner().plan().await.unwrap_or_default();
                if !plan.is_empty() {
                    session_state.transcript.push(Block::Plan { entries: plan });
                }
                if let Ok(totals) = bridge.runner().usage_totals().await {
                    session_state.generation = GenerationStats::from_totals(totals);
                }
                session_state.tasks = bridge
                    .runner()
                    .background_tasks()
                    .await
                    .unwrap_or_default();
                session_state.children = bridge.runner().children().await;
            }
            state.tabs.open(&id, &title);
            state.overlay = None;
        }
        Effect::ReloadHistory { session } => {
            background::spawn_reload_history(handles, session);
        }
        Effect::NewSession => {
            let id = format!("s-{}", now_ms().0);
            let model = handles
                .default_model
                .clone()
                .unwrap_or_else(|| "no model".to_owned());
            state
                .sessions
                .insert(id.clone(), SessionState::new(&id, &model));
            state.tabs.open(&id, "");
            state.overlay = None;
        }
        Effect::CloseSession { id } => {
            if let Some(bridge) = handles.bridges.remove(&id) {
                bridge.close().await;
            }
            state.sessions.remove(&id);
            if let Some(index) = state
                .tabs
                .entries()
                .iter()
                .position(|entry| entry.id == id)
            {
                state.tabs.close(index);
            }
            if state.tabs.is_empty() {
                state.running = false;
            }
        }
        Effect::WriteConfig { key, value, scope } => {
            let result = write_config_key(
                &mut handles.writer,
                &handles.workspace_root,
                &key,
                &value,
                scope,
                now_ms(),
            )
            .await;
            refresh_config_state(state, handles);
            let _ = handles.engine_tx.send(EngineMessage::ConfigWritten(result));
        }
        Effect::WriteConfigMany { entries, scope } => {
            let mut result = Ok(format!("saved {} setting(s) ({})", entries.len(), scope.as_str()));
            for (key, value) in entries {
                if let Err(error) = write_config_key(
                    &mut handles.writer,
                    &handles.workspace_root,
                    &key,
                    &value,
                    scope,
                    now_ms(),
                )
                .await
                {
                    result = Err(error);
                    break;
                }
            }
            refresh_config_state(state, handles);
            let _ = handles.engine_tx.send(EngineMessage::ConfigWritten(result));
        }
        Effect::WriteSetting { key, value, scope } => {
            if let Err(error) = handles.writer.set(&key, &value, scope, now_ms()).await {
                state.set_toast(error.to_string(), ToastKind::Error);
            }
            refresh_config_state(state, handles);
        }
        Effect::WriteSettingMany { entries, scope } => {
            for (key, value) in entries {
                if let Err(error) = handles.writer.set(&key, &value, scope, now_ms()).await {
                    state.set_toast(error.to_string(), ToastKind::Error);
                    break;
                }
            }
            refresh_config_state(state, handles);
        }
        Effect::ResetSettingMany { keys, scope } => {
            for key in keys {
                if let Err(error) = handles.writer.reset(&key, scope).await {
                    state.set_toast(error.to_string(), ToastKind::Error);
                    break;
                }
            }
            refresh_config_state(state, handles);
        }
        Effect::DismissAutoStudy => {
            match handles
                .auto_study
                .record(lh_core::AutoStudy::Never, now_ms())
                .await
            {
                Ok(()) => state.auto_study = lh_core::AutoStudy::Never,
                Err(error) => state.set_toast(error.to_string(), ToastKind::Error),
            }
        }
        Effect::LoadMemoryPresence { session } => {
            if !handles.bridges.contains_key(&session) {
                if let Err(error) = spawn_session_open(
                    &session,
                    PendingSessionAction::LoadMemoryPresence,
                    handles,
                ) {
                    state.set_toast(error, ToastKind::Error);
                    state.study = crate::modes::StudyPhase::Idle;
                }
                return;
            }
            let present = match handles.bridges.get(&session) {
                Some(bridge) => bridge.runner().has_memory_entries().await,
                None => false,
            };
            let _ = handles
                .engine_tx
                .send(EngineMessage::MemoryPresence { session, present });
        }
        Effect::ResetConfig { key, scope } => {
            let result = handles
                .writer
                .reset(&key, scope)
                .await
                .map(|_| {
                    rust_i18n::t!("config.saved", key = key.as_str(), scope = scope.as_str())
                        .to_string()
                })
                .map_err(|error| error.to_string());
            refresh_config_state(state, handles);
            let _ = handles.engine_tx.send(EngineMessage::ConfigWritten(result));
        }
        Effect::ResetConfigMany { keys, scope } => {
            let mut result = Ok(format!("removed {} key(s) ({})", keys.len(), scope.as_str()));
            for key in keys {
                if let Err(error) = handles.writer.reset(&key, scope).await {
                    result = Err(error.to_string());
                    break;
                }
            }
            refresh_config_state(state, handles);
            let _ = handles.engine_tx.send(EngineMessage::ConfigWritten(result));
        }
        Effect::RevokeGrant(entry) => {
            let session_grants = active_session_grants(handles, state);
            let result = config::revoke_grant(
                &handles.project_grants,
                &handles.project_trust,
                session_grants.as_ref(),
                &entry,
            )
            .await;
            let _ = handles.engine_tx.send(EngineMessage::GrantRevoked(result));
        }
        Effect::StoreApiKey { provider, key } => {
            background::spawn_store_api_key(handles, provider, key);
        }
        Effect::RemoveCredential { provider, method } => {
            background::spawn_remove_credential(handles, provider, method);
        }
        Effect::CreateCustomProvider(spec) => {
            let home = handles.home.clone();
            let credentials = handles.credentials.clone();
            let tx = handles.engine_tx.clone();
            let provider = spec.id.clone();
            tokio::spawn(async move {
                let result = match login::plan_custom_provider(&home, &spec) {
                    Ok(plan) => match login::write_custom_provider(&plan) {
                        Ok(saved_dir) => {
                            let saved_path = saved_dir.display().to_string();
                            let cred_result = match &plan.api_key {
                                Some(key) => {
                                    login::store_api_key(&credentials, &plan.id, key, now_ms())
                                        .await
                                }
                                None => Ok(()),
                            };
                            (saved_path, cred_result)
                        }
                        Err(error) => (String::new(), Err(error)),
                    },
                    Err(error) => (String::new(), Err(error)),
                };
                let _ = tx.send(EngineMessage::CustomProviderCreated {
                    provider,
                    saved_path: result.0,
                    result: result.1,
                });
            });
        }
        Effect::CreateStarterExtension { spec, scope } => {
            let workspace_root = handles.workspace_root.clone();
            let home = handles.home.clone();
            let tx = handles.engine_tx.clone();
            let name = spec.name.clone();
            tokio::spawn(async move {
                let result = lh_core::bootstrap::scaffold_starter_extension(
                    &workspace_root,
                    &home,
                    scope,
                    &spec,
                )
                .map(|plan| plan.directory.display().to_string())
                .map_err(|error| error.to_string());
                let _ = tx.send(EngineMessage::StarterExtensionCreated { name, result });
            });
        }
        Effect::InstallExtension { source, scope } => {
            let workspace_root = handles.workspace_root.clone();
            let current_dir = handles.current_dir.clone();
            let home = handles.home.clone();
            let user = handles.user.clone();
            let project = handles.project.clone();
            let tx = handles.engine_tx.clone();
            let name = source.clone();
            tokio::spawn(async move {
                let result = lh_core::bootstrap::install_extension(
                    &workspace_root,
                    &home,
                    &current_dir,
                    scope,
                    &source,
                    &user,
                    &project,
                    now_ms(),
                )
                .await
                .map(|record| format!("{} at {}", record.extension_name, record.source_spec))
                .map_err(|error| error.to_string());
                let _ = tx.send(EngineMessage::ExtensionInstalled { name, result });
            });
        }
        Effect::RefreshProviders => {
            background::spawn_refresh_providers(handles);
        }
        Effect::BeginSubscription { provider, method } => {
            let saved = login::saved_tokens(&handles.credentials, &provider, &method).await;
            match login::begin_subscription(&handles.login, saved.as_ref()).await {
                Ok(attempt) => {
                    let url = attempt.authorize_url.clone();
                    let _ = handles.engine_tx.send(EngineMessage::SubscriptionUrl {
                        provider: provider.clone(),
                        url: Ok(url),
                    });
                    let login_handle = handles.login.clone();
                    let engine_tx = handles.engine_tx.clone();
                    tokio::spawn(async move {
                        let result =
                            login::complete_subscription(&login_handle, attempt, &provider, now_ms())
                                .await;
                        let _ =
                            engine_tx.send(EngineMessage::SubscriptionDone { provider, result });
                    });
                }
                Err(error) => {
                    let _ = handles.engine_tx.send(EngineMessage::SubscriptionUrl {
                        provider,
                        url: Err(error),
                    });
                }
            }
        }
        Effect::SetModel {
            session,
            reference,
            scope,
        } => {
            let previous_provider = handles
                .default_model
                .as_deref()
                .and_then(|m| m.split('/').next())
                .unwrap_or("")
                .to_owned();
            let next_provider = reference.split('/').next().unwrap_or("").to_owned();
            let provider_changed = !previous_provider.is_empty() && previous_provider != next_provider;
            let config_res = handles
                .writer
                .set("model", &reference, scope, now_ms())
                .await
                .map_err(|error| error.to_string());
            let session_res = if provider_changed {
                if let Some(old_bridge) = handles.bridges.remove(&session) {
                    old_bridge.close().await;
                }
                Ok(())
            } else {
                match handles.bridges.get(&session) {
                    Some(bridge) => bridge
                        .runner()
                        .set_model(&reference, now_ms())
                        .await
                        .map_err(|error| error.to_string()),
                    None => Ok(()),
                }
            };
            let result = config_res.and(session_res);
            if result.is_ok() {
                refresh_config_state(state, handles);
                handles.default_model = Some(reference.clone());
                state.current_provider = next_provider;
                if let Some(session_state) = state.sessions.get_mut(&session) {
                    session_state.model = reference.clone();
                }
                let catalog_store = handles.catalog_store.clone();
                let tx = handles.engine_tx.clone();
                let target_session = session.clone();
                let target_ref = reference.clone();
                tokio::spawn(async move {
                    let window =
                        crate::startup::lookup_cached_window(&catalog_store, &target_ref).await;
                    let _ = tx.send(EngineMessage::ModelWindowLoaded {
                        session: target_session,
                        window,
                    });
                });
            }
            let _ = handles.engine_tx.send(EngineMessage::ModelSet {
                reference,
                scope,
                result,
            });
        }
        Effect::LoadModels {
            target,
            provider_filter,
            scope,
            focus_effort,
        } => {
            background::spawn_load_models(handles, target, provider_filter, scope, focus_effort);
        }
        Effect::LoadConfigModelSlot { slot, scope } => {
            background::spawn_load_config_model_slot(handles, slot, scope);
        }
        Effect::LoadOnboardingModels { scope } => {
            background::spawn_load_onboarding_models(handles, scope);
        }
        Effect::LoadSessions => {
            background::spawn_load_sessions(handles);
        }
        Effect::LoadConfig(target) => {
            background::spawn_load_config(handles, state, target);
        }
        Effect::LoadTree { session } => {
            background::spawn_load_tree(handles, session);
        }
        Effect::Rewind {
            session,
            ordinal,
            prefill,
        } => {
            let result = match handles.bridges.get(&session) {
                Some(bridge) => bridge
                    .runner()
                    .set_active_leaf(ordinal, now_ms())
                    .await
                    .map_err(|error| error.to_string()),
                None => Err("no active session".to_owned()),
            };
            let _ = handles.engine_tx.send(EngineMessage::Rewound {
                session,
                prefill,
                result,
            });
        }
        Effect::LoadPlan { session } => {
            background::spawn_load_plan(handles, session);
        }
        Effect::WritePlan { session, entries } => {
            let result = match handles.bridges.get(&session) {
                Some(bridge) => bridge
                    .runner()
                    .set_plan(entries, now_ms())
                    .await
                    .map_err(|error| error.to_string()),
                None => Err("no active session".to_owned()),
            };
            let _ = handles.engine_tx.send(EngineMessage::PlanWritten(result));
        }
        Effect::SideRequest {
            session,
            question,
            cancel,
        } => {
            if !handles.bridges.contains_key(&session) {
                if let Err(error) = spawn_session_open(
                    &session,
                    PendingSessionAction::SideRequest { question, cancel },
                    handles,
                ) {
                    let _ = handles.engine_tx.send(EngineMessage::BtwFinished {
                        session,
                        result: Err(error),
                    });
                }
                return;
            }
            let Some(bridge) = handles.bridges.get(&session) else {
                return;
            };
            let runner = std::sync::Arc::clone(bridge.runner());
            let engine_tx = handles.engine_tx.clone();
            let (delta_tx, mut delta_rx) = mpsc::unbounded_channel::<lh_core::ModelStreamEvent>();
            let forward_session = session.clone();
            let forward_tx = engine_tx.clone();
            tokio::spawn(async move {
                while let Some(event) = delta_rx.recv().await {
                    if let lh_core::ModelStreamEvent::TextDelta(text) = event {
                        let _ = forward_tx.send(EngineMessage::BtwDelta {
                            session: forward_session.clone(),
                            text,
                        });
                    }
                }
            });
            tokio::spawn(async move {
                let mut clock = now_ms;
                let result = runner
                    .side_request(&question, delta_tx, cancel, &mut clock)
                    .await
                    .map_err(|error| error.to_string());
                let _ = engine_tx.send(EngineMessage::BtwFinished { session, result });
            });
        }
        Effect::LoadContext { session } => {
            background::spawn_load_context(handles, session);
        }
        Effect::RequestCompaction {
            session,
            instructions,
        } => {
            background::spawn_request_compaction(handles, session, instructions);
        }
        Effect::LoadFiles {
            request_id,
            session,
            prefix,
        } => {
            background::spawn_load_files(handles, request_id, session, prefix);
        }
        Effect::RefreshSkills => {
            background::spawn_refresh_skills(handles);
        }
        Effect::LoadSkill {
            session,
            name,
            args,
            typed,
        } => {
            background::spawn_load_skill(handles, session, name, args, typed);
        }
        Effect::BackgroundCommand { session } => {
            if let Some(bridge) = handles.bridges.get(&session) {
                let detached = bridge.runner().background_foreground_command()
                    || bridge.runner().background_foreground_subtask();
                if !detached {
                    state.set_toast(rust_i18n::t!("app.no_running_command"), ToastKind::Info);
                }
            }
        }
        Effect::LoadTaskOutput { session, task_id } => {
            background::spawn_load_task_output(handles, session, task_id);
        }
        Effect::EnsureTurn { session } => {
            if let Some(bridge) = handles.bridges.get(&session) {
                bridge.ensure_turn().await;
            }
        }
        Effect::Notify { message } => {
            let _ = notifications::emit(&message);
        }
        Effect::Copy { text } => {
            let _ = terminal::copy_text(&text);
        }
        Effect::ExportTranscript { session } => match export_transcript(state, handles, &session).await {
            Ok(path) => state.set_toast(
                rust_i18n::t!("app.exported", path = path.display().to_string()),
                ToastKind::Success,
            ),
            Err(error) => state.set_toast(
                rust_i18n::t!("app.export_failed", detail = error.as_str()),
                ToastKind::Error,
            ),
        },
        Effect::SetMouseCapture(enabled) => {
            on_mouse_capture(enabled);
        }
        Effect::Redraw => {}
        Effect::LoadAgents { direct_args } => {
            let agents = lh_core::all_catalog_entries(&handles.shared_configuration.get());
            let _ = handles.engine_tx.send(EngineMessage::AgentsLoaded {
                agents,
                direct_args,
            });
        }
        Effect::LoadWorkflows { direct_args } => {
            let files = lh_core::discover_workflows(&handles.home, &handles.workspace_root);
            let _ = handles.engine_tx.send(EngineMessage::WorkflowsLoaded {
                files,
                direct_args,
            });
        }
        Effect::RunSubtask {
            session,
            backend,
            agent,
            task,
        } => {
            if !handles.bridges.contains_key(&session) {
                if let Err(error) = spawn_session_open(
                    &session,
                    PendingSessionAction::RunSubtask {
                        backend,
                        agent,
                        task,
                    },
                    handles,
                ) {
                    state.set_toast(error, ToastKind::Error);
                }
                return;
            }
            let Some(bridge) = handles.bridges.get(&session) else {
                return;
            };
            let runner = std::sync::Arc::clone(bridge.runner());
            let tx = handles.engine_tx.clone();
            tokio::spawn(async move {
                let result = runner
                    .request_subtask(
                        lh_core::SubtaskRequest {
                            backend: Some(backend),
                            agent,
                            task,
                            label: None,
                            model: None,
                        },
                        now_ms(),
                    )
                    .await
                    .map(Box::new)
                    .map_err(|error| error.to_string());
                let _ = tx.send(EngineMessage::SubtaskFinished { session, result });
            });
        }
        Effect::RunWorkflow {
            session,
            name,
            path,
            origin,
            arguments,
        } => {
            if !handles.bridges.contains_key(&session) {
                if let Err(error) = spawn_session_open(
                    &session,
                    PendingSessionAction::RunWorkflow {
                        name,
                        path,
                        origin,
                        arguments,
                    },
                    handles,
                ) {
                    state.set_toast(error, ToastKind::Error);
                }
                return;
            }
            let Some(bridge) = handles.bridges.get(&session) else {
                return;
            };
            let runner = std::sync::Arc::clone(bridge.runner());
            let tx = handles.engine_tx.clone();
            let file = lh_core::WorkflowFile {
                name: name.clone(),
                path,
                origin,
            };
            let source = match lh_core::read_workflow_source(&file) {
                Ok(source) => source,
                Err(error) => {
                    let _ = tx.send(EngineMessage::WorkflowFinished {
                        session,
                        result: Err(error.to_string()),
                    });
                    return;
                }
            };
            let trust_store = handles.project_trust.clone();
            let (arguments, budget_tokens) = parse_workflow_arguments(&arguments);
            state.set_sticky_toast(
                rust_i18n::t!("app.workflow_progress", name = name.as_str(), phase = ""),
                ToastKind::Info,
            );
            tokio::spawn(async move {
                if origin == lh_core::WorkflowOrigin::Project {
                    let decider = crate::engine::InteractiveTrustDecider {
                        engine_tx: tx.clone(),
                    };
                    match lh_core::ensure_workflow_trusted(
                        &trust_store,
                        &decider,
                        &name,
                        &source,
                        now_ms(),
                    )
                    .await
                    {
                        Ok(true) => {}
                        Ok(false) => {
                            let _ = tx.send(EngineMessage::WorkflowFinished {
                                session,
                                result: Err(rust_i18n::t!(
                                    "app.workflow_trust_refused",
                                    name = name.as_str()
                                )
                                .to_string()),
                            });
                            return;
                        }
                        Err(error) => {
                            let _ = tx.send(EngineMessage::WorkflowFinished {
                                session,
                                result: Err(error.to_string()),
                            });
                            return;
                        }
                    }
                }
                let result = runner
                    .run_workflow(
                        &name,
                        origin,
                        &source,
                        arguments,
                        budget_tokens,
                        None,
                        now_ms(),
                    )
                    .await
                    .map_err(|error| error.to_string());
                let _ = tx.send(EngineMessage::WorkflowFinished { session, result });
            });
        }
        Effect::RunResearch { session, launch } => {
            if !handles.bridges.contains_key(&session) {
                if let Err(error) = spawn_session_open(
                    &session,
                    PendingSessionAction::RunResearch { launch },
                    handles,
                ) {
                    state.set_toast(error, ToastKind::Error);
                }
                return;
            }
            let Some(bridge) = handles.bridges.get(&session) else {
                return;
            };
            let runner = std::sync::Arc::clone(bridge.runner());
            let tx = handles.engine_tx.clone();
            tokio::spawn(async move {
                let result = runner
                    .run_research(*launch, now_ms())
                    .await
                    .map(Box::new)
                    .map_err(|error| error.to_string());
                let _ = tx.send(EngineMessage::ResearchFinished { session, result });
            });
        }
        Effect::OpenChildSession { id } => match open_read_only(handles, &id).await {
            Ok((blocks, model)) => {
                let _ = handles.engine_tx.send(EngineMessage::ReadOnlyLoaded {
                    session: id,
                    blocks,
                    model,
                });
            }
            Err(error) => state.set_toast(error, ToastKind::Error),
        },
        Effect::ReloadExtensions => {
            background::spawn_refresh_skills(handles);
            let active_id = state
                .tabs
                .active_id()
                .filter(|id| {
                    state
                        .sessions
                        .get(*id)
                        .is_some_and(|session| !session.read_only)
                })
                .map(str::to_owned);
            let had_active_bridge = active_id
                .as_deref()
                .is_some_and(|id| handles.bridges.contains_key(id));
            match handles.reload_extensions().await {
                Ok(report) => {
                    state.providers = report.provider_choices;
                    state.extensions = handles.loaded_extensions.clone();
                    state.acp_agents = handles
                        .loaded_extensions
                        .iter()
                        .filter_map(|ext| ext.acp_agent.clone())
                        .collect();
                    if let Some(session) = state.active_session_mut() {
                        for error in report.errors {
                            session.transcript.push_local_system(error);
                        }
                    }
                    state.set_toast(
                        rust_i18n::t!(
                            "app.reloaded",
                            extensions = report.extension_count,
                            providers = report.provider_count
                        ),
                        ToastKind::Success,
                    );
                    if had_active_bridge
                        && let Some(id) = active_id
                        && let Err(error) =
                            spawn_session_open(&id, PendingSessionAction::Reloaded, handles)
                    {
                        state.set_toast(error, ToastKind::Error);
                    }
                }
                Err(error) => {
                    state.set_toast(
                        rust_i18n::t!("app.reload_failed", detail = error.as_str()),
                        ToastKind::Error,
                    );
                }
            }
        }
        Effect::Quit => {
            state.running = false;
        }
    }
}

fn parse_workflow_arguments(text: &str) -> (serde_json::Value, Option<u64>) {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return (serde_json::Value::Null, None);
    }
    if let Ok(mut value) = serde_json::from_str::<serde_json::Value>(trimmed)
        && value.is_object()
    {
        let budget = value
            .get("budget_tokens")
            .and_then(serde_json::Value::as_u64)
            .filter(|budget| *budget > 0);
        if budget.is_some() {
            value
                .as_object_mut()
                .map(|object| object.remove("budget_tokens"));
        }
        return (value, budget);
    }
    (serde_json::json!({ "text": trimmed }), None)
}

async fn export_transcript(
    state: &AppState,
    handles: &Handles,
    session: &str,
) -> Result<std::path::PathBuf, String> {
    let (blocks, model) = match handles.bridges.get(session) {
        Some(bridge) => {
            let blocks = background::load_history_blocks(bridge.runner()).await;
            let model = state
                .sessions
                .get(session)
                .map(|session_state| session_state.model.clone())
                .or_else(|| handles.default_model.clone())
                .unwrap_or_else(|| "no model".to_owned());
            (blocks, model)
        }
        None => open_read_only(handles, session).await?,
    };
    let markdown = crate::transcript::transcript_markdown(session, &model, &blocks);
    let name: String = session
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect();
    let path = handles
        .workspace_root
        .join(format!("lh-transcript-{name}.md"));
    std::fs::write(&path, markdown)
        .map_err(|error| error.to_string())?;
    Ok(path)
}

async fn open_read_only(handles: &Handles, id: &str) -> Result<(Vec<Block>, String), String> {
    let session_id = lh_core::SessionId::new(id).map_err(|error| error.to_string())?;
    let sessions = handles.workspace_root.join(".agents").join("sessions");
    let view = lh_core::bootstrap::open_read_only_session(&sessions, &session_id)
        .await
        .map_err(|error| error.to_string())?;
    let metadata = view.metadata().await.map_err(|error| error.to_string())?;
    let mut entries = Vec::new();
    let mut after = None;
    loop {
        let page = view
            .history_page(after, PAGE_SIZE)
            .await
            .map_err(|error| error.to_string())?;
        if page.is_empty() {
            break;
        }
        after = Some(page[page.len() - 1].ordinal);
        entries.extend(page);
    }
    let model = metadata.model.unwrap_or_else(|| {
        handles
            .default_model
            .clone()
            .unwrap_or_else(|| "no model".to_owned())
    });
    Ok((background::entries_to_blocks(&entries), model))
}

pub async fn write_config_key(
    writer: &mut lh_core::ConfigurationWriter,
    workspace_root: &std::path::Path,
    key: &str,
    value: &str,
    scope: WriteScope,
    now: lh_core::TimestampMs,
) -> Result<String, String> {
    if key == "theme" {
        theme::load_theme(workspace_root, value)?;
    }
    writer
        .set(key, value, scope, now)
        .await
        .map(|_| rust_i18n::t!("config.saved", key = key, scope = scope.as_str()).to_string())
        .map_err(|error| error.to_string())
}

pub fn refresh_theme_from_config(
    state: &mut AppState,
    workspace_root: &std::path::Path,
    configuration: &lh_core::Configuration,
) {
    let configured = theme::ThemeKey::resolve(configuration);
    let (new_theme, diagnostic) = theme::active_theme(workspace_root, &configured);
    state.theme = new_theme;
    if let Some(message) = diagnostic {
        state.set_toast(message, ToastKind::Warning);
    }
}

fn refresh_config_state(state: &mut AppState, handles: &mut Handles) {
    let configuration = handles.writer.configuration();
    handles
        .shared_configuration
        .replace(configuration.clone());
    let now = now_ms();
    for bridge in handles.bridges.values() {
        bridge.runner().observe_mode(now);
    }
    state.mode = lh_core::ApprovalModeKey::resolve(configuration)
        .resolved_for_variant(cfg!(feature = "bundled"))
        .as_str()
        .to_owned();
    state.reviewer_model =
        lh_core::ReviewerModelKey::resolve(configuration).map(|r| r.as_str().to_owned());
    let primary_model = lh_core::ModelKey::resolve(configuration).map(|r| r.as_str().to_owned());
    state.reviewer_model_configured = state.reviewer_model.is_some() || primary_model.is_some();
    state.edit_mode = lh_core::EditModeKey::resolve(configuration)
        .as_str()
        .to_owned();
    state.edit_apply_model =
        lh_core::ApplyModelKey::resolve(configuration).map(|r| r.as_str().to_owned());
    state.subagent_runner = configuration
        .resolved_text("subagents.backend")
        .unwrap_or("lh")
        .to_owned();
    state.subagent_general_enabled = lh_core::SubagentsGeneralEnabledKey::resolve(configuration);
    let refreshed_exts =
        background::refresh_extension_summaries(&handles.loaded_extensions, configuration);
    handles.loaded_extensions = refreshed_exts.clone();
    state.acp_agents = refreshed_exts
        .iter()
        .filter_map(|ext| ext.acp_agent.clone())
        .collect();
    state.extensions = refreshed_exts;
    refresh_theme_from_config(state, &handles.workspace_root, configuration);
    state.notifications_enabled =
        crate::notifications::NotificationsEnabledKey::resolve(configuration);
    state.keymap = crate::keymap::Keymap::defaults()
        .with_overrides(&crate::keymap::KeymapOverridesKey::resolve(configuration));
    if let Some(reference) = lh_core::ModelKey::resolve(configuration) {
        handles.default_model = Some(reference.as_str().to_owned());
    }
    let thinking = lh_core::ThinkingKey::resolve(configuration).as_f64();
    handles.thinking = thinking;
    state.thinking = thinking;
}

fn active_session_grants(handles: &Handles, state: &AppState) -> Option<lh_core::SessionGrants> {
    let id = state.tabs.active_id()?;
    handles
        .bridges
        .get(id)
        .map(|bridge| bridge.runner().session_grants())
}
