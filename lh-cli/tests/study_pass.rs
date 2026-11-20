#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use lh_cli::app::effect::Effect;
use lh_cli::app::state::{AppState, EngineMessage, Overlay, TurnOutcome};
use lh_cli::app::update::{Event, update};
use lh_cli::modes::StudyPhase;
use lh_cli::terminal::{Input, Key};
use lh_core::WriteScope;

fn studied_entry(state: &mut AppState) {
    state.mode = "allow_edits".to_owned();
    state.reviewer_model_configured = true;
    state.auto_study = lh_core::AutoStudy::Ask;
}

fn cycle_to_auto(state: &mut AppState) -> Vec<Effect> {
    update(state, Event::Input(Input::Key(Key::BackTab)))
}

fn presence(state: &mut AppState, present: bool) -> Vec<Effect> {
    update(
        state,
        Event::Engine(EngineMessage::MemoryPresence { session: "test".to_owned(), present }),
    )
}

fn turn_finished(state: &mut AppState, outcome: TurnOutcome) -> Vec<Effect> {
    update(
        state,
        Event::Engine(EngineMessage::TurnFinished {
            session: "test".to_owned(),
            outcome,
            sandbox_summary: None,
        }),
    )
}

fn mode_write(effects: &[Effect]) -> Option<String> {
    effects.iter().find_map(|effect| match effect {
        Effect::WriteSetting { key, value, .. } if key == "approval.mode" => Some(value.clone()),
        _ => None,
    })
}

fn submit_text(effects: &[Effect]) -> Option<String> {
    effects.iter().find_map(|effect| match effect {
        Effect::Submit { text, .. } => Some(text.clone()),
        _ => None,
    })
}

#[test]
fn entering_auto_unstudied_offers_the_study_pass() {
    let mut state = common::test_state();
    studied_entry(&mut state);

    let effects = cycle_to_auto(&mut state);
    assert!(matches!(effects[0], Effect::LoadMemoryPresence { .. }));
    assert_eq!(state.study, StudyPhase::Checking { session: "test".to_owned() });
    assert!(mode_write(&effects).is_none());

    let effects = presence(&mut state, false);
    assert!(effects.is_empty());
    assert!(matches!(state.overlay, Some(Overlay::StudyOffer(_))));
    assert_eq!(state.study, StudyPhase::Offering { session: "test".to_owned() });
    assert_eq!(state.mode, "allow_edits");
}

#[test]
fn a_studied_project_switches_to_auto_instantly() {
    let mut state = common::test_state();
    studied_entry(&mut state);
    cycle_to_auto(&mut state);
    let effects = presence(&mut state, true);
    assert_eq!(mode_write(&effects).as_deref(), Some("auto"));
    assert_eq!(state.study, StudyPhase::Idle);
    assert!(state.overlay.is_none());
}

#[test]
fn not_now_activates_auto_without_learning() {
    let mut state = common::test_state();
    studied_entry(&mut state);
    cycle_to_auto(&mut state);
    presence(&mut state, false);

    update(&mut state, Event::Input(Input::Key(Key::Down)));
    let effects = update(&mut state, Event::Input(Input::Key(Key::Enter)));

    assert_eq!(mode_write(&effects).as_deref(), Some("auto"));
    assert!(submit_text(&effects).is_none());
    assert_eq!(state.study, StudyPhase::Idle);
    assert!(state.overlay.is_none());
}

#[test]
fn never_persists_and_suppresses_later_offers() {
    let mut state = common::test_state();
    studied_entry(&mut state);
    cycle_to_auto(&mut state);
    presence(&mut state, false);

    update(&mut state, Event::Input(Input::Key(Key::Down)));
    update(&mut state, Event::Input(Input::Key(Key::Down)));
    let effects = update(&mut state, Event::Input(Input::Key(Key::Enter)));

    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::WriteSetting { key, value, scope }
            if key == "approval.auto_study" && value == "never" && *scope == WriteScope::Project
    )));
    assert_eq!(mode_write(&effects).as_deref(), Some("auto"));

    state.auto_study = lh_core::AutoStudy::Never;
    state.mode = "manual".to_owned();
    let effects = cycle_to_auto(&mut state);
    assert_eq!(mode_write(&effects).as_deref(), Some("allow_edits"));
    state.mode = "allow_edits".to_owned();
    let effects = cycle_to_auto(&mut state);
    assert_eq!(mode_write(&effects).as_deref(), Some("auto"));
    assert!(!effects.iter().any(|effect| matches!(effect, Effect::LoadMemoryPresence { .. })));
}

#[test]
fn learn_runs_a_visible_turn_and_activates_when_entries_land() {
    let mut state = common::test_state();
    studied_entry(&mut state);
    cycle_to_auto(&mut state);
    presence(&mut state, false);

    let effects = update(&mut state, Event::Input(Input::Key(Key::Enter)));
    let prompt = submit_text(&effects).expect("the study prompt is submitted");
    assert_eq!(prompt, lh_cli::modes::prompt());
    assert_eq!(state.study, StudyPhase::Learning { session: "test".to_owned() });
    assert_eq!(state.mode, "allow_edits");
    let session = state.sessions.get("test").unwrap();
    assert!(session.transcript.blocks().iter().any(|block| matches!(
        block,
        lh_cli::transcript::Block::User { text } if text == &prompt
    )));

    let effects = turn_finished(&mut state, TurnOutcome::Completed(1));
    assert!(matches!(effects[0], Effect::LoadMemoryPresence { .. }));
    let effects = presence(&mut state, true);
    assert_eq!(mode_write(&effects).as_deref(), Some("auto"));
    assert_eq!(state.study, StudyPhase::Idle);
    assert_eq!(
        state.status_message.as_deref(),
        Some("study complete; permission mode: auto")
    );
}

#[test]
fn a_turn_end_without_entries_keeps_the_pass_running() {
    let mut state = common::test_state();
    studied_entry(&mut state);
    cycle_to_auto(&mut state);
    presence(&mut state, false);
    update(&mut state, Event::Input(Input::Key(Key::Enter)));

    turn_finished(&mut state, TurnOutcome::Completed(1));
    let effects = presence(&mut state, false);
    assert!(mode_write(&effects).is_none());
    assert_eq!(state.study, StudyPhase::Learning { session: "test".to_owned() });
    assert_eq!(state.mode, "allow_edits");
}

#[test]
fn interrupting_the_pass_restores_the_previous_mode() {
    let mut state = common::test_state();
    studied_entry(&mut state);
    cycle_to_auto(&mut state);
    presence(&mut state, false);
    update(&mut state, Event::Input(Input::Key(Key::Enter)));

    let effects = update(&mut state, Event::Input(Input::Key(Key::Ctrl('c'))));
    assert!(effects.iter().any(|effect| matches!(effect, Effect::Interrupt { .. })));
    assert_eq!(state.study, StudyPhase::Idle);
    assert_eq!(state.mode, "allow_edits");
    assert_eq!(
        state.status_message.as_deref(),
        Some("study canceled; permission mode unchanged")
    );

    let effects = turn_finished(&mut state, TurnOutcome::Interrupted);
    assert!(mode_write(&effects).is_none());
    assert_eq!(state.study, StudyPhase::Idle);
}

#[test]
fn esc_closes_the_offer_without_switching() {
    let mut state = common::test_state();
    studied_entry(&mut state);
    cycle_to_auto(&mut state);
    presence(&mut state, false);

    let effects = update(&mut state, Event::Input(Input::Key(Key::Esc)));
    assert!(effects.is_empty());
    assert_eq!(state.study, StudyPhase::Idle);
    assert_eq!(state.mode, "allow_edits");
    assert!(state.overlay.is_none());
}

#[test]
fn the_learn_auto_command_starts_the_pass_even_under_never() {
    let mut state = common::test_state();
    studied_entry(&mut state);
    state.auto_study = lh_core::AutoStudy::Never;
    state.sessions.get_mut("test").unwrap().composer.insert("/learn-auto");

    let effects = update(&mut state, Event::Input(Input::Key(Key::Enter)));
    assert_eq!(submit_text(&effects).as_deref(), Some(lh_cli::modes::prompt().as_str()));
    assert_eq!(state.study, StudyPhase::Learning { session: "test".to_owned() });
}

#[test]
fn the_pass_needs_a_reviewer_model_and_an_idle_session() {
    let mut state = common::test_state();
    studied_entry(&mut state);
    state.reviewer_model_configured = false;
    state.sessions.get_mut("test").unwrap().composer.insert("/learn-auto");
    let effects = update(&mut state, Event::Input(Input::Key(Key::Enter)));
    assert!(effects.is_empty());
    assert_eq!(state.study, StudyPhase::Idle);
    assert_eq!(
        state.status_message.as_deref(),
        Some("auto needs a reviewer model; set approval.reviewer.model with /config")
    );

    state.reviewer_model_configured = true;
    state.sessions.get_mut("test").unwrap().running_turn = true;
    state.sessions.get_mut("test").unwrap().composer.insert("/learn-auto");
    let effects = update(&mut state, Event::Input(Input::Key(Key::Enter)));
    assert!(effects.is_empty());
    assert_eq!(
        state.status_message.as_deref(),
        Some("cannot start the study pass while a turn runs")
    );
}