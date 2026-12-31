pub(crate) use super::slash_command::write_mode;
use super::{
    composer_input::handle_input,
    effect::Effect,
    engine_reply::handle_engine,
    pointer_dispatch::{handle_mouse_click, handle_mouse_scroll, handle_scrollbar_set},
    state::{AppState, Overlay},
    workflow_event::refresh_workflow_screen,
};
pub use super::{
    composer_input::submit_composer, event::Event, session_event::footer_count,
    slash_command::execute_command,
};

const REFRESH_INTERVAL_MS: u64 = 1_000;

pub fn update(state: &mut AppState, event: Event) -> Vec<Effect> {
    let now = crate::engine::unix_ms();
    state.drop_withdrawn_requests(now);
    let covered = state.has_overlay();
    let effects = handle_event(state, event);
    if covered && !state.has_overlay() {
        state.user_requests.restart_grace(now);
    }
    effects
}

fn handle_event(state: &mut AppState, event: Event) -> Vec<Effect> {
    match event {
        Event::Engine(message) => handle_engine(state, message),
        Event::Input(input) => handle_input(state, input),
        Event::MouseClick { target, is_double } => handle_mouse_click(state, target, is_double),
        Event::MouseScroll { zone, up } => handle_mouse_scroll(state, zone, up),
        Event::ScrollbarSet {
            zone,
            offset,
            max_offset,
        } => handle_scrollbar_set(state, zone, offset, max_offset),
        Event::Tick => {
            state.tick = state.tick.wrapping_add(1);
            state.clear_expired_toast();
            refresh_running_view(state)
        }
    }
}

fn refresh_running_view(state: &mut AppState) -> Vec<Effect> {
    let Some(refresh) = running_view(state) else {
        return Vec::new();
    };
    let now = crate::engine::now_ms().0.max(0) as u64;
    if now.saturating_sub(state.refreshed_ms) < REFRESH_INTERVAL_MS {
        return Vec::new();
    }
    state.refreshed_ms = now;
    vec![refresh]
}

fn running_view(state: &AppState) -> Option<Effect> {
    if let Some(Overlay::TaskOutput { task, .. }) = state.active_overlay() {
        return task
            .summary
            .state
            .is_active()
            .then(|| Effect::RefreshTaskOutput {
                session: state.active_id.clone(),
                task_id: task.summary.task_id.clone(),
            });
    }
    if let Some(Overlay::DynamicWorkflow(flow)) = state.active_overlay() {
        return flow
            .shows_running_run()
            .then(|| refresh_workflow_screen(state))
            .flatten();
    }
    let follows_the_end = state
        .active_session()
        .is_some_and(|session| session.transcript.following_bottom());
    let is_running_child = state.viewing_child() && state.is_running_child(&state.active_id);
    (is_running_child && follows_the_end).then(|| Effect::OpenChildSession {
        id: state.active_id.clone(),
    })
}
