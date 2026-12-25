pub(crate) use super::slash_command::write_mode;
use super::{
    composer_input::handle_input,
    effect::Effect,
    engine_reply::handle_engine,
    pointer_dispatch::{handle_mouse_click, handle_mouse_scroll, handle_scrollbar_set},
    state::AppState,
};
pub use super::{
    composer_input::submit_composer, engine_reply::provider_choices, event::Event,
    session_event::footer_count, slash_command::execute_command,
};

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
            child_view_refresh(state)
        }
    }
}

fn child_view_refresh(state: &mut AppState) -> Vec<Effect> {
    if !state.viewing_child() {
        return Vec::new();
    }
    let now = crate::engine::now_ms().0.max(0) as u64;
    if now.saturating_sub(state.child_view_refreshed_ms) < 1_000 {
        return Vec::new();
    }
    let running = state
        .sessions
        .get(state.root_session_id())
        .is_some_and(|root| {
            root.children.iter().any(|child| {
                child.child_id.as_str() == state.active_id
                    && child.state == lh_core::api::session::TaskState::Running
            })
        });
    if !running {
        return Vec::new();
    }
    let following = state
        .active_session()
        .is_some_and(|session| session.transcript.following_bottom());
    if !following {
        return Vec::new();
    }
    state.child_view_refreshed_ms = now;
    vec![Effect::OpenChildSession {
        id: state.active_id.clone(),
    }]
}
