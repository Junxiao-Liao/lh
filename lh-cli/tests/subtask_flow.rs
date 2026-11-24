#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use lh_cli::app::effect::Effect;
use lh_cli::app::state::{AppState, EngineMessage, Overlay};
use lh_cli::app::update::{Event, update};
use lh_cli::terminal::{Input, Key};
use lh_cli::transcript::Block;
use lh_core::{CatalogEntry, ChildAccess, SessionEvent, SubtaskOutcome, TaskState};

fn agent(name: &str, enabled: bool) -> CatalogEntry {
    CatalogEntry {
        backend: "lh".to_owned(),
        name: name.to_owned(),
        description: format!("{name} description"),
        access: if name == "general" { ChildAccess::Write } else { ChildAccess::ReadOnly },
        model: Some("acme/m1".to_owned()),
        harness: None,
        enabled,
    }
}

fn external_agent(name: &str) -> CatalogEntry {
    CatalogEntry {
        backend: name.to_owned(),
        name: name.to_owned(),
        description: format!("{name} harness"),
        access: ChildAccess::Write,
        model: None,
        harness: Some(format!("{name}-acp")),
        enabled: true,
    }
}

fn key(state: &mut AppState, key: Key) -> Vec<Effect> {
    update(state, Event::Input(Input::Key(key)))
}

fn engine(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
    update(state, Event::Engine(message))
}

#[test]
fn the_subtask_command_loads_the_agent_catalog() {
    let mut state = common::test_state();
    state.sessions.get_mut("test").unwrap().composer.insert("/subtask");
    let effects = key(&mut state, Key::Enter);
    assert!(matches!(effects[0], Effect::LoadAgents));
}

#[test]
fn the_flow_selects_an_agent_then_launches_the_task() {
    let mut state = common::test_state();
    engine(&mut state, EngineMessage::AgentsLoaded(vec![agent("explore", true), agent("general", false)]));
    assert!(matches!(state.overlay, Some(Overlay::Subtask(_))));
    key(&mut state, Key::Enter);
    // The task editor stage: type the brief and launch.
    for character in "find the gate".chars() {
        key(&mut state, Key::Char(character));
    }
    let effects = key(&mut state, Key::Enter);
    assert!(matches!(
        effects[0],
        Effect::RunSubtask { ref session, ref backend, ref agent, ref task }
            if session == "test" && backend == "lh" && agent == "explore" && task == "find the gate"
    ));
    assert!(state.overlay.is_none());
}

#[test]
fn a_disabled_agent_stays_listed_with_an_actionable_message() {
    let mut state = common::test_state();
    engine(&mut state, EngineMessage::AgentsLoaded(vec![agent("explore", true), agent("general", false)]));
    key(&mut state, Key::Down);
    key(&mut state, Key::Enter);
    assert!(matches!(state.overlay, Some(Overlay::Subtask(_))));
    if let Some(Overlay::Subtask(flow)) = &state.overlay {
        assert!(flow.message.as_deref().unwrap().contains("disabled"));
    }
}

#[test]
fn an_empty_brief_does_not_launch() {
    let mut state = common::test_state();
    engine(&mut state, EngineMessage::AgentsLoaded(vec![agent("explore", true)]));
    key(&mut state, Key::Enter);
    let effects = key(&mut state, Key::Enter);
    assert!(effects.is_empty());
    assert!(matches!(state.overlay, Some(Overlay::Subtask(_))));
}

#[test]
fn esc_closes_the_flow() {
    let mut state = common::test_state();
    engine(&mut state, EngineMessage::AgentsLoaded(vec![agent("explore", true)]));
    key(&mut state, Key::Esc);
    assert!(state.overlay.is_none());
}

#[test]
fn an_external_entry_shows_its_harness_and_launches() {
    let mut state = common::test_state();
    engine(&mut state, EngineMessage::AgentsLoaded(vec![external_agent("codex")]));
    let Some(Overlay::Subtask(flow)) = &state.overlay else {
        panic!("the selector opens");
    };
    let lh_cli::subtask::SubtaskStage::SelectAgent { selection, .. } = &flow.stage else {
        panic!("the selector starts on the agent list");
    };
    assert!(selection.visible()[0].1.contains("harness codex-acp"));
    key(&mut state, Key::Enter);
    for character in "trace the bug".chars() {
        key(&mut state, Key::Char(character));
    }
    let effects = key(&mut state, Key::Enter);
    assert!(matches!(
        effects[0],
        Effect::RunSubtask { ref backend, ref agent, ref task, .. }
            if backend == "codex" && agent == "codex" && task == "trace the bug"
    ));
}

#[test]
fn coexisting_backends_list_default_first_and_launch_any_selected_backend() {
    let mut state = common::test_state();
    // External default first, then lh built-ins, then another external backend.
    let agents = vec![
        external_agent("codex"),
        agent("explore", true),
        agent("general", false),
        external_agent("gemini"),
    ];
    engine(&mut state, EngineMessage::AgentsLoaded(agents));
    let Some(Overlay::Subtask(flow)) = &state.overlay else {
        panic!("the selector opens");
    };
    let lh_cli::subtask::SubtaskStage::SelectAgent { selection, .. } = &flow.stage else {
        panic!("the selector starts on the agent list");
    };
    assert!(selection.visible()[0].1.starts_with("codex"));
    assert!(selection.visible()[1].1.starts_with("explore [lh]"));
    assert!(selection.visible()[3].1.starts_with("gemini"));
    // Move to the non-default external backend (gemini) and launch it.
    key(&mut state, Key::Down);
    key(&mut state, Key::Down);
    key(&mut state, Key::Down);
    key(&mut state, Key::Enter);
    for character in "audit api".chars() {
        key(&mut state, Key::Char(character));
    }
    let effects = key(&mut state, Key::Enter);
    assert!(matches!(
        effects[0],
        Effect::RunSubtask { ref backend, ref agent, ref task, .. }
            if backend == "gemini" && agent == "gemini" && task == "audit api"
    ));
}

#[test]
fn subtask_outcomes_report_status_and_the_report_block_comes_from_the_event() {
    let mut state = common::test_state();
    engine(&mut state, EngineMessage::SubtaskFinished {
        session: "test".to_owned(),
        result: Ok(Box::new(SubtaskOutcome::Pending)),
    });
    assert!(state.status_message.as_deref().unwrap().contains("boundary"));
    engine(&mut state, EngineMessage::SubtaskFinished {
        session: "test".to_owned(),
        result: Ok(Box::new(SubtaskOutcome::Refused("agent general is disabled".to_owned()))),
    });
    assert!(state.status_message.as_deref().unwrap().contains("disabled"));
    update(&mut state, Event::Engine(EngineMessage::Session {
        session: "test".to_owned(),
        event: SessionEvent::SubtaskReportStored {
            ordinal: lh_core::EntryOrdinal(5),
            child_id: lh_core::SessionId::new("c-1").unwrap(),
            agent: "explore".to_owned(),
            status: TaskState::Completed,
            report: "the gate lives in tools/approval".to_owned(),
        },
    }));
    assert!(state.sessions["test"].transcript.blocks().iter().any(|block| matches!(
        block, Block::System { text } if text.contains("the gate lives in tools/approval")
    )));
}
