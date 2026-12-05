pub use super::{
    composer_input::submit_composer,
    engine_reply::provider_choices,
    event::Event,
    session_event::footer_count,
    slash_command::execute_command,
};
pub(crate) use super::slash_command::{enter_auto_mode, start_study, write_mode};
use super::{
    composer_input::handle_input,
    effect::Effect,
    engine_reply::handle_engine,
    pointer_dispatch::{handle_mouse_click, handle_mouse_scroll, handle_scrollbar_set},
    state::AppState,
};

pub fn update(state: &mut AppState, event: Event) -> Vec<Effect> {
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
            Vec::new()
        }
    }
}
