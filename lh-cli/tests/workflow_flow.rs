#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use lh_cli::app::effect::Effect;
use lh_cli::app::state::{AppState, EngineMessage, Overlay};
use lh_cli::app::update::{Event, update};
use lh_cli::terminal::{Input, Key};
use lh_cli::transcript::Block;
use lh_core::{SessionEvent, WorkflowFile, WorkflowOrigin, WorkflowOutcome, WorkflowRunId, WorkflowRunState, WorkflowSummary};

fn file(name: &str, origin: WorkflowOrigin) -> WorkflowFile {
    WorkflowFile {
        name: name.to_owned(),
        path: std::path::PathBuf::from(format!("/tmp/{name}.lua")),
        origin,
    }
}

fn key(state: &mut AppState, key: Key) -> Vec<Effect> {
    update(state, Event::Input(Input::Key(key)))
}

fn engine(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
    update(state, Event::Engine(message))
}

#[test]
fn the_workflow_command_loads_discovered_scripts() {
    let mut state = common::test_state();
    state.sessions.get_mut("test").unwrap().composer.insert("/workflow");
    let effects = key(&mut state, Key::Enter);
    assert!(matches!(effects[0], Effect::LoadWorkflows));
}

#[test]
fn the_flow_selects_a_workflow_then_launches_with_arguments() {
    let mut state = common::test_state();
    engine(&mut state, EngineMessage::WorkflowsLoaded(vec![file("review", WorkflowOrigin::User)]));
    assert!(matches!(state.overlay, Some(Overlay::Workflow(_))));
    key(&mut state, Key::Enter);
    for character in "{\"path\":\"src\"}".chars() {
        key(&mut state, Key::Char(character));
    }
    let effects = key(&mut state, Key::Enter);
    assert!(matches!(
        effects[0],
        Effect::RunWorkflow { ref session, ref name, ref arguments, origin, .. }
            if session == "test" && name == "review" && arguments == "{\"path\":\"src\"}" && origin == WorkflowOrigin::User
    ));
    assert!(state.overlay.is_none());
}

#[test]
fn an_empty_selection_reports_no_workflows() {
    let mut state = common::test_state();
    engine(&mut state, EngineMessage::WorkflowsLoaded(Vec::new()));
    if let Some(Overlay::Workflow(flow)) = &state.overlay {
        let lines = lh_cli::workflows::overlay_lines(flow, 70, &state.theme);
        assert!(lines.iter().any(|line| line.to_string().contains("no workflows")));
    } else {
        panic!("the workflow overlay must open");
    }
}

#[test]
fn progress_events_update_the_status_and_the_result_lands_in_the_transcript() {
    let mut state = common::test_state();
    let summary = WorkflowSummary {
        run_id: WorkflowRunId::new("wf-1").unwrap(),
        name: "review".to_owned(),
        state: WorkflowRunState::Running,
        phase: Some("scan".to_owned()),
    };
    update(&mut state, Event::Engine(EngineMessage::Session {
        session: "test".to_owned(),
        event: SessionEvent::WorkflowUpdated { workflow: summary },
    }));
    assert!(state.status_message.as_deref().unwrap().contains("scan"));
    engine(&mut state, EngineMessage::WorkflowFinished {
        session: "test".to_owned(),
        result: Ok(WorkflowOutcome {
            run_id: WorkflowRunId::new("wf-1").unwrap(),
            state: WorkflowRunState::Completed,
            result: Some("3 findings".to_owned()),
        }),
    });
    assert!(state.status_message.is_none());
    assert!(state.sessions["test"].transcript.blocks().iter().any(|block| matches!(
        block, Block::System { text } if text.contains("3 findings")
    )));
}

#[test]
fn a_trust_prompt_starts_on_deny_and_up_enter_allows() {
    let mut state = common::test_state();
    let (answer, mut response) = tokio::sync::oneshot::channel();
    engine(&mut state, EngineMessage::TrustPrompt {
        name: "workflow:review".to_owned(),
        summary: "workflow review".to_owned(),
        answer,
    });
    assert!(matches!(state.overlay, Some(Overlay::Trust { .. })));
    key(&mut state, Key::Enter);
    assert!(!response.try_recv().unwrap());
    assert!(state.overlay.is_none());

    let (answer, mut response) = tokio::sync::oneshot::channel();
    engine(&mut state, EngineMessage::TrustPrompt {
        name: "workflow:review".to_owned(),
        summary: "workflow review".to_owned(),
        answer,
    });
    key(&mut state, Key::Up);
    key(&mut state, Key::Enter);
    assert!(response.try_recv().unwrap());
    assert!(state.overlay.is_none());
}

#[test]
fn a_trust_prompt_esc_denies() {
    let mut state = common::test_state();
    let (answer, mut response) = tokio::sync::oneshot::channel();
    engine(&mut state, EngineMessage::TrustPrompt {
        name: "workflow:review".to_owned(),
        summary: "workflow review".to_owned(),
        answer,
    });
    key(&mut state, Key::Esc);
    assert!(!response.try_recv().unwrap());
}
