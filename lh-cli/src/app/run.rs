use ratatui::{Terminal, backend::Backend};
use tokio::sync::mpsc;

use super::{
    effect::Effect,
    event::{EngineMessage, Event, SessionOpened},
    executor::execute,
    frame_scheduler::FrameScheduler,
    pointer::{PointerState, handle_pointer},
    session_open::{apply_startup_resume, finish_session_open},
    state::{AppState, Overlay},
    update::update,
};
use crate::{
    render::{self, RenderMetrics},
    startup::Handles,
    terminal::{Input, MouseAction},
    transcript::RenderCache,
    ui::ScrollZone,
};

const MAX_EVENT_BATCH: usize = 64;

#[derive(Default)]
struct EventOutcome {
    needs_redraw: bool,
    layout_dirty: bool,
    stop_batch: bool,
}

#[allow(clippy::too_many_arguments)]
pub async fn run<B: Backend>(
    terminal: &mut Terminal<B>,
    mut state: AppState,
    mut handles: Handles,
    mut input_rx: mpsc::UnboundedReceiver<Input>,
    mut engine_rx: mpsc::UnboundedReceiver<EngineMessage>,
    resume: Option<crate::cli::ResumeTarget>,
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
            let effects =
                super::overlay_input::maybe_load_onboarding_step_models(&state, &mut flow);
            state.push_overlay(Overlay::Onboarding(Box::new(flow)));
            execute(effects, &mut state, &mut handles, &mut on_mouse_capture).await;
        }
    }

    let mut cache = RenderCache::new();
    let mut scheduler = FrameScheduler::new();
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
                        .sync_scroll(metrics.total_lines, metrics.transcript_area.height as usize);
                }
                let (overlay_scroll_offset, max_overlay_scroll) = metrics
                    .hit_map
                    .scrollbar_for_zone(ScrollZone::OverlayPrimary)
                    .map(|(scrollbar, _)| (scrollbar.offset, scrollbar.max_offset))
                    .unwrap_or((0, 0));
                crate::app::overlay_input::clamp_overlay_primary_scroll(
                    &mut state,
                    overlay_scroll_offset,
                    max_overlay_scroll,
                );
                last_metrics = Some(metrics);
            }
            needs_redraw = false;
        }

        let event = if let Some(event) = deferred_event.take() {
            event
        } else {
            tokio::select! {
                Some(input) = input_rx.recv() => Event::Input(input),
                Some(message) = engine_rx.recv() => Event::Engine(message),
                _ = scheduler.next_wakeup(&state) => Event::Tick,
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
            )
            .await;
            needs_redraw |= outcome.needs_redraw;
            layout_dirty |= outcome.layout_dirty;
            stop_batch |= outcome.stop_batch;
        }
    }
    for bridge in handles.bridges.values() {
        bridge.interrupt();
        let _ = tokio::time::timeout(std::time::Duration::from_secs(3), bridge.close()).await;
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
        if matches!(
            mouse.action,
            MouseAction::ScrollUp | MouseAction::ScrollDown
        ) {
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
                    let force_clear = apply_redraw_effects(terminal, cache, &effects);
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
            let force_clear = apply_redraw_effects(terminal, cache, &effects);
            execute(effects, state, handles, on_mouse_capture).await;
            outcome.needs_redraw = true;
            outcome.layout_dirty = true;
            outcome.stop_batch = force_clear || !state.running;
            return outcome;
        }
        if matches!(
            mouse.action,
            MouseAction::Down | MouseAction::Drag | MouseAction::Up
        ) && let Some(metrics) = last_metrics
        {
            let (events, copy_effect) = handle_pointer(state, *mouse, metrics, pointer);
            outcome.layout_dirty = events.iter().any(|event| {
                matches!(
                    event,
                    Event::MouseScroll { .. }
                        | Event::ScrollbarSet { .. }
                        | Event::MouseClick { .. }
                )
            });
            let mut effects = Vec::new();
            for pointer_event in events {
                effects.extend(update(state, pointer_event));
            }
            if let Some(effect) = copy_effect {
                effects.push(effect);
            }
            let force_clear = apply_redraw_effects(terminal, cache, &effects);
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

    let effects = update(state, event);
    let force_clear = apply_redraw_effects(terminal, cache, &effects);
    execute(effects, state, handles, on_mouse_capture).await;
    outcome.needs_redraw = true;
    outcome.layout_dirty = true;
    outcome.stop_batch = force_clear || !state.running;
    outcome
}

fn apply_redraw_effects<B: Backend>(
    terminal: &mut Terminal<B>,
    cache: &mut RenderCache,
    effects: &[Effect],
) -> bool {
    let force_clear = effects
        .iter()
        .any(|effect| matches!(effect, Effect::Redraw));
    if force_clear {
        cache.clear();
        let _ = terminal.clear();
    }
    force_clear
}
