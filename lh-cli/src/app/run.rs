use std::time::Duration;

use ratatui::{Terminal, backend::Backend};
use tokio::sync::mpsc;

use super::{
    event::{EngineMessage, Event, SessionOpened},
    executor::{execute, run_pending_extension_reload},
    frame_scheduler::FrameScheduler,
    pointer::{PointerState, handle_pointer},
    session_open::{apply_startup_resume, finish_session_open},
    state::{AppState, Overlay},
    update::update,
};
use crate::{
    render::{self, RenderMetrics},
    shutdown_signal::shutdown_requested,
    startup::Handles,
    terminal::{Input, MouseAction, drop_unwanted_colors},
    transcript::RenderCache,
    ui::ScrollZone,
};

const MAX_EVENT_BATCH: usize = 64;
const SESSION_CLOSE_LIMIT: Duration = Duration::from_secs(3);

#[derive(Default)]
struct EventOutcome {
    needs_redraw: bool,
    layout_dirty: bool,
    stop_batch: bool,
}

pub struct RunOptions {
    pub resume: Option<crate::cli::ResumeTarget>,
    pub initial_prompt: Option<String>,
}

pub async fn run<B: Backend>(
    terminal: &mut Terminal<B>,
    state: AppState,
    mut handles: Handles,
    input_rx: mpsc::UnboundedReceiver<Input>,
    engine_rx: mpsc::UnboundedReceiver<EngineMessage>,
    options: RunOptions,
) -> Result<(), String> {
    let events = run_events(terminal, state, &mut handles, input_rx, engine_rx, options);
    let outcome = tokio::select! {
        outcome = Box::pin(events) => outcome,
        () = shutdown_requested() => Ok(()),
    };
    close_sessions(&handles).await;
    outcome
}

async fn close_sessions(handles: &Handles) {
    for bridge in handles.bridges.values() {
        bridge.interrupt();
        let _ = tokio::time::timeout(SESSION_CLOSE_LIMIT, bridge.close()).await;
    }
}

async fn run_events<B: Backend>(
    terminal: &mut Terminal<B>,
    mut state: AppState,
    handles: &mut Handles,
    mut input_rx: mpsc::UnboundedReceiver<Input>,
    mut engine_rx: mpsc::UnboundedReceiver<EngineMessage>,
    options: RunOptions,
) -> Result<(), String> {
    initialize_session(&mut state, handles, options).await;

    let mut cache = RenderCache::new();
    let mut scheduler = FrameScheduler::new();
    let mut needs_redraw = true;
    let mut last_metrics: Option<RenderMetrics> = None;
    let mut pointer = PointerState::default();
    let mut deferred_event: Option<Event> = None;

    while state.running {
        if needs_redraw {
            last_metrics = Some(redraw(terminal, &mut state, &mut cache)?);
            needs_redraw = false;
        }
        let event = match deferred_event.take() {
            Some(event) => event,
            None => tokio::select! {
                Some(input) = input_rx.recv() => Event::Input(input),
                Some(message) = engine_rx.recv() => Event::Engine(message),
                _ = scheduler.next_wakeup(&state) => Event::Tick,
            },
        };
        let first = Box::pin(process_event(
            event,
            &mut state,
            handles,
            &last_metrics,
            &mut pointer,
        ))
        .await;
        needs_redraw |= first.needs_redraw;
        let mut layout_dirty = first.layout_dirty;
        let mut stop_batch = first.stop_batch;
        let mut batch_len = 1;

        while state.running && !stop_batch && batch_len < MAX_EVENT_BATCH {
            let Some(next) = input_rx
                .try_recv()
                .ok()
                .map(Event::Input)
                .or_else(|| engine_rx.try_recv().ok().map(Event::Engine))
            else {
                break;
            };
            if layout_dirty && matches!(next, Event::Input(Input::Mouse(_))) {
                deferred_event = Some(next);
                break;
            }
            batch_len += 1;
            let outcome = Box::pin(process_event(
                next,
                &mut state,
                handles,
                &last_metrics,
                &mut pointer,
            ))
            .await;
            needs_redraw |= outcome.needs_redraw;
            layout_dirty |= outcome.layout_dirty;
            stop_batch |= outcome.stop_batch;
        }
    }
    Ok(())
}

async fn initialize_session(state: &mut AppState, handles: &mut Handles, options: RunOptions) {
    let RunOptions {
        resume,
        initial_prompt,
    } = options;
    let has_resume = resume.is_some();
    if let Some(target) = resume {
        Box::pin(apply_startup_resume(target, state, handles)).await;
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
        let effects = super::update::submit_composer(state);
        Box::pin(execute(effects, state, handles)).await;
    }
    if !has_resume && !has_prompt {
        let has_connected_provider = state.providers.iter().any(|provider| provider.configured);
        let has_model = handles.default_model.is_some();
        if crate::onboarding::needs_initial_setup(has_connected_provider, has_model) {
            let mut flow =
                crate::onboarding::OnboardingFlow::first_run(has_connected_provider, has_model);
            let effects = super::overlay_input::maybe_load_onboarding_step_models(state, &mut flow);
            state.push_overlay(Overlay::Onboarding(Box::new(flow)));
            Box::pin(execute(effects, state, handles)).await;
        }
    }
}

fn redraw<B: Backend>(
    terminal: &mut Terminal<B>,
    state: &mut AppState,
    cache: &mut RenderCache,
) -> Result<RenderMetrics, String> {
    let mut metrics_slot = None;
    terminal
        .draw(|frame| {
            metrics_slot = Some(render::draw(frame, state, cache));
            drop_unwanted_colors(frame.buffer_mut(), &state.theme);
        })
        .map_err(|error| error.to_string())?;
    let metrics = metrics_slot.unwrap_or_default();
    if let Some(session) = state.active_session_mut() {
        session
            .transcript
            .sync_scroll(metrics.total_lines, metrics.transcript_area.height as usize);
    }
    let (overlay_scroll_offset, max_overlay_scroll) = metrics
        .hit_map
        .scrollbar_for_zone(ScrollZone::OverlayPrimary)
        .map_or((0, 0), |(scrollbar, _)| {
            (scrollbar.offset, scrollbar.max_offset)
        });
    crate::app::overlay_input::clamp_overlay_primary_scroll(
        state,
        overlay_scroll_offset,
        max_overlay_scroll,
    );
    Ok(metrics)
}

async fn process_event(
    event: Event,
    state: &mut AppState,
    handles: &mut Handles,
    last_metrics: &Option<RenderMetrics>,
    pointer: &mut PointerState,
) -> EventOutcome {
    if let Event::Input(Input::Mouse(mouse)) = &event {
        return process_mouse_event(*mouse, state, handles, last_metrics, pointer).await;
    }
    let mut outcome = EventOutcome::default();
    if let Event::Engine(EngineMessage::SessionOpened(opened)) = event {
        let SessionOpened { id, result, after } = *opened;
        finish_session_open(id, result, after, state, handles).await;
        Box::pin(run_pending_extension_reload(state, handles)).await;
        outcome.needs_redraw = true;
        outcome.layout_dirty = true;
        outcome.stop_batch = !state.running;
        return outcome;
    }
    let effects = update(state, event);
    Box::pin(execute(effects, state, handles)).await;
    Box::pin(run_pending_extension_reload(state, handles)).await;
    outcome.needs_redraw = true;
    outcome.layout_dirty = true;
    outcome.stop_batch = !state.running;
    outcome
}

async fn process_mouse_event(
    mouse: crate::terminal::MouseInput,
    state: &mut AppState,
    handles: &mut Handles,
    last_metrics: &Option<RenderMetrics>,
    pointer: &mut PointerState,
) -> EventOutcome {
    let mut outcome = EventOutcome::default();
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
    if matches!(
        mouse.action,
        MouseAction::ScrollUp | MouseAction::ScrollDown
    ) {
        return process_scroll_event(mouse, state, handles, last_metrics).await;
    }
    if matches!(
        mouse.action,
        MouseAction::Down | MouseAction::Drag | MouseAction::Up
    ) && let Some(metrics) = last_metrics
    {
        let (events, copy_effect) = handle_pointer(state, mouse, metrics, pointer);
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
        Box::pin(execute(effects, state, handles)).await;
    }
    outcome.needs_redraw = true;
    outcome.stop_batch |= !state.running;
    outcome
}

async fn process_scroll_event(
    mouse: crate::terminal::MouseInput,
    state: &mut AppState,
    handles: &mut Handles,
    last_metrics: &Option<RenderMetrics>,
) -> EventOutcome {
    let mut outcome = EventOutcome::default();
    let zone = last_metrics
        .as_ref()
        .and_then(|metrics| metrics.hit_map.scroll_zone_at(mouse.column, mouse.row));
    if let Some(scroll_zone) = zone
        && scroll_zone != ScrollZone::Transcript
    {
        if let Some((bar, _)) = last_metrics
            .as_ref()
            .and_then(|metrics| metrics.hit_map.scrollbar_for_zone(scroll_zone))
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
                    zone: scroll_zone,
                    offset,
                    max_offset: bar.max_offset,
                },
            );
            Box::pin(execute(effects, state, handles)).await;
            outcome.layout_dirty = true;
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
    Box::pin(execute(effects, state, handles)).await;
    outcome.needs_redraw = true;
    outcome.layout_dirty = true;
    outcome.stop_batch = !state.running;
    outcome
}
