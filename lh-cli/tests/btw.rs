#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::{Arc, atomic::Ordering};

use lh_cli::app::effect::Effect;
use lh_cli::app::state::{EngineMessage, Overlay};
use lh_cli::app::update::{Event, update};
use lh_cli::terminal::{Input, Key};
use lh_cli::transcript::Block;
use lh_core::{SideAnswer, Usage};

fn key(state: &mut lh_cli::app::state::AppState, key: Key) -> Vec<Effect> {
    update(state, Event::Input(Input::Key(key)))
}

fn type_text(state: &mut lh_cli::app::state::AppState, text: &str) {
    for character in text.chars() {
        key(state, Key::Char(character));
    }
}

fn open_btw(state: &mut lh_cli::app::state::AppState) -> Vec<Effect> {
    type_text(state, "/btw");
    key(state, Key::Enter);
    type_text(state, "what changed?");
    key(state, Key::Enter)
}

#[test]
fn the_btw_command_opens_the_overlay_and_requests_a_side_call() {
    let mut state = common::test_state();
    let effects = open_btw(&mut state);
    let Some(Effect::SideRequest { session, question, cancel }) = effects.first() else {
        panic!("expected a side request effect, got {effects:?}");
    };
    assert_eq!(session, "test");
    assert_eq!(question, "what changed?");
    assert!(!cancel.load(Ordering::Relaxed));
    let Some(Overlay::Btw(overlay)) = &state.overlay else {
        panic!("expected the btw overlay");
    };
    assert!(overlay.pending);
    assert_eq!(overlay.question, "what changed?");
    assert!(state.sessions["test"].transcript.blocks().is_empty());
}

#[test]
fn deltas_stream_into_the_overlay_and_the_finish_records_usage() {
    let mut state = common::test_state();
    open_btw(&mut state);
    update(
        &mut state,
        Event::Engine(EngineMessage::BtwDelta { session: "test".to_owned(), text: "side ".to_owned() }),
    );
    update(
        &mut state,
        Event::Engine(EngineMessage::BtwDelta { session: "test".to_owned(), text: "answer".to_owned() }),
    );
    let Some(Overlay::Btw(overlay)) = &state.overlay else {
        panic!("expected the btw overlay");
    };
    assert_eq!(overlay.answer, "side answer");
    assert!(overlay.pending);

    update(
        &mut state,
        Event::Engine(EngineMessage::BtwFinished {
            session: "test".to_owned(),
            result: Ok(SideAnswer {
                text: Some("side answer".to_owned()),
                usage: Some(Usage { output: 7, ..Usage::default() }),
                duration_ms: 100,
                cancelled: false,
            }),
        }),
    );
    let Some(Overlay::Btw(overlay)) = &state.overlay else {
        panic!("expected the btw overlay");
    };
    assert!(!overlay.pending);
    assert_eq!(overlay.answer, "side answer");
    let generation = state.sessions["test"].generation;
    assert_eq!(generation.total_output, 7);
    assert_eq!(generation.total_duration_ms, 100);
    assert!(state.sessions["test"].transcript.blocks().is_empty());
}

#[test]
fn esc_cancels_the_call_and_closes_without_touching_the_turn() {
    let mut state = common::test_state();
    state.sessions.get_mut("test").unwrap().running_turn = true;
    state.sessions.get_mut("test").unwrap().transcript.push(Block::User { text: "main task".to_owned() });
    let effects = open_btw(&mut state);
    let cancel = match effects.first() {
        Some(Effect::SideRequest { cancel, .. }) => Arc::clone(cancel),
        _ => panic!("expected a side request effect"),
    };
    let effects = key(&mut state, Key::Esc);
    assert!(effects.is_empty());
    assert!(state.overlay.is_none());
    assert!(cancel.load(Ordering::Relaxed));
    let session = &state.sessions["test"];
    assert!(session.running_turn);
    assert_eq!(session.transcript.blocks().len(), 1);
}

#[test]
fn an_empty_question_returns_usage() {
    let mut state = common::test_state();
    type_text(&mut state, "/btw");
    key(&mut state, Key::Enter);
    let effects = key(&mut state, Key::Enter);
    assert!(effects.is_empty());
    assert!(state.overlay.is_none());
    assert!(state.status_message.is_some());
}

#[test]
fn a_failed_side_call_shows_the_error_in_the_overlay() {
    let mut state = common::test_state();
    open_btw(&mut state);
    update(
        &mut state,
        Event::Engine(EngineMessage::BtwFinished {
            session: "test".to_owned(),
            result: Err("provider unreachable".to_owned()),
        }),
    );
    let Some(Overlay::Btw(overlay)) = &state.overlay else {
        panic!("expected the btw overlay");
    };
    assert!(!overlay.pending);
    assert_eq!(overlay.error.as_deref(), Some("provider unreachable"));
}

#[test]
fn the_overlay_renders_the_question_answer_and_hint() {
    let mut state = common::test_state();
    open_btw(&mut state);
    update(
        &mut state,
        Event::Engine(EngineMessage::BtwDelta { session: "test".to_owned(), text: "the answer".to_owned() }),
    );
    let Some(Overlay::Btw(overlay)) = &state.overlay else {
        panic!("expected the btw overlay");
    };
    let lines = lh_cli::btw::render(overlay, 70, &state.theme);
    let text: String = lines
        .iter()
        .flat_map(|line| line.spans.iter().map(|span| span.content.to_string()))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("what changed?"));
    assert!(text.contains("the answer"));
    assert!(text.contains("thinking"));
    assert!(text.contains("esc"));
}