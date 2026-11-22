#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use lh_cli::app::effect::Effect;
use lh_cli::app::state::{AppState, EngineMessage};
use lh_cli::app::update::{Event, update};
use lh_cli::terminal::{Input, Key};
use lh_cli::transcript::Block;

fn engine(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
    update(state, Event::Engine(message))
}

#[test]
fn a_read_only_child_session_opens_with_history_and_gates_submission() {
    let mut state = common::test_state();
    engine(&mut state, EngineMessage::ReadOnlyLoaded {
        session: "c-1".to_owned(),
        blocks: vec![
            Block::User { text: "find the gate".to_owned() },
            Block::Assistant { text: "the gate lives in tools/approval".to_owned() },
        ],
        model: "acme/m1".to_owned(),
    });
    let session = &state.sessions["c-1"];
    assert!(session.read_only);
    assert_eq!(session.model, "acme/m1");
    assert_eq!(session.transcript.blocks().len(), 2);
    assert_eq!(state.tabs.active_id(), Some("c-1"));

    // Submission is gated: the composer clears without a Submit effect.
    let session = state.sessions.get_mut("c-1").unwrap();
    session.composer.insert("write something");
    let effects = update(&mut state, Event::Input(Input::Key(Key::Enter)));
    assert!(effects.is_empty());
    assert!(state.sessions["c-1"].composer.is_empty());
}

#[test]
fn the_session_command_with_an_id_requests_opening_it() {
    let mut state = common::test_state();
    state.sessions.get_mut("test").unwrap().composer.insert("/session c-1");
    let effects = update(&mut state, Event::Input(Input::Key(Key::Enter)));
    assert!(matches!(effects[0], Effect::OpenSession { ref id } if id == "c-1"));
}
