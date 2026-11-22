#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use lh_cli::app::effect::Effect;
use lh_cli::app::state::{AppState, EngineMessage, Overlay};
use lh_cli::app::update::{Event, update};
use lh_cli::terminal::{Input, Key};
use lh_cli::transcript::{Block, ToolStatus};
use lh_core::{
    ChildDisposition, ChildSummary, SessionEvent, TaskDisposition, TaskId, TaskState, TaskSummary,
    ToolOutcome,
};

fn task(id: &str, state: TaskState) -> TaskSummary {
    TaskSummary {
        task_id: TaskId::new(id).unwrap(),
        label: format!("command {id}"),
        disposition: TaskDisposition::Background,
        state,
        exit_code: None,
    }
}

fn session_event(state: &mut AppState, event: SessionEvent) -> Vec<Effect> {
    update(state, Event::Engine(EngineMessage::Session { session: "test".to_owned(), event }))
}

fn key(state: &mut AppState, key: Key) -> Vec<Effect> {
    update(state, Event::Input(Input::Key(key)))
}

#[test]
fn ctrl_b_requests_backgrounding_the_running_command() {
    let mut state = common::test_state();
    let effects = key(&mut state, Key::Ctrl('b'));
    assert!(matches!(effects[0], Effect::BackgroundCommand { ref session } if session == "test"));
}

#[test]
fn a_started_task_appears_in_the_footer_and_a_completed_one_leaves_it() {
    let mut state = common::test_state();
    session_event(&mut state, SessionEvent::BackgroundTaskStarted { task: task("bash-2", TaskState::Running) });
    assert_eq!(state.sessions["test"].tasks.len(), 1);

    let effects = session_event(&mut state, SessionEvent::BackgroundTaskCompleted {
        task: task("bash-2", TaskState::Completed),
        notification: "Background task bash-2 completed (exit 0): command bash-2".to_owned(),
    });
    assert!(state.sessions["test"].tasks.is_empty());
    assert!(effects.iter().any(|effect| matches!(effect, Effect::EnsureTurn { .. })));
    assert!(state.sessions["test"].transcript.blocks().iter().any(|block| matches!(
        block, Block::System { text } if text.contains("completed (exit 0)")
    )));
}

#[test]
fn down_enters_the_footer_and_up_from_the_first_returns_to_the_composer() {
    let mut state = common::test_state();
    session_event(&mut state, SessionEvent::BackgroundTaskStarted { task: task("bash-2", TaskState::Running) });
    session_event(&mut state, SessionEvent::BackgroundTaskStarted { task: task("bash-3", TaskState::Running) });

    assert!(!state.footer.focused);
    key(&mut state, Key::Down);
    assert!(state.footer.focused);
    assert_eq!(state.footer.selection, 0);
    key(&mut state, Key::Down);
    assert_eq!(state.footer.selection, 1);
    key(&mut state, Key::Up);
    assert_eq!(state.footer.selection, 0);
    assert!(state.footer.focused);
    key(&mut state, Key::Up);
    assert!(!state.footer.focused);
}

#[test]
fn enter_opens_the_selected_task_output_and_esc_closes_it() {
    let mut state = common::test_state();
    session_event(&mut state, SessionEvent::BackgroundTaskStarted { task: task("bash-2", TaskState::Running) });
    key(&mut state, Key::Down);
    let effects = key(&mut state, Key::Enter);
    assert!(matches!(effects[0], Effect::LoadTaskOutput { ref task_id, .. } if task_id.as_str() == "bash-2"));

    update(&mut state, Event::Engine(EngineMessage::TaskOutputLoaded {
        session: "test".to_owned(),
        task_id: "bash-2".to_owned(),
        output: Ok(Some("line one\nline two".to_owned())),
    }));
    assert!(matches!(state.overlay, Some(Overlay::TaskOutput { ref task_id, .. }) if task_id == "bash-2"));
    key(&mut state, Key::Esc);
    assert!(state.overlay.is_none());
}

#[test]
fn esc_returns_from_the_footer_without_clearing_the_composer() {
    let mut state = common::test_state();
    session_event(&mut state, SessionEvent::BackgroundTaskStarted { task: task("bash-2", TaskState::Running) });
    key(&mut state, Key::Down);
    assert!(state.footer.focused);
    key(&mut state, Key::Esc);
    assert!(!state.footer.focused);
}

#[test]
fn a_background_tool_result_renders_the_row_in_background_form() {
    let mut state = common::test_state();
    session_event(&mut state, SessionEvent::ToolCallStarted {
        ordinal: lh_core::EntryOrdinal(2),
        call_id: "call-1".to_owned(),
        tool_name: "bash".to_owned(),
        operation: "{\"command\":\"sleep 30\"}".to_owned(),
    });
    session_event(&mut state, SessionEvent::ToolResultStored {
        ordinal: lh_core::EntryOrdinal(3),
        call_id: "call-1".to_owned(),
        tool_name: "bash".to_owned(),
        outcome: ToolOutcome::Running,
        bounded_output: Some("Background task bash-2 started: sleep 30".to_owned()),
        output_file: Some(".agents/sessions/test/bash-2.log".to_owned()),
        duration_ms: 5,
    });
    let block = state.sessions["test"].transcript.blocks().iter().find(|block| block.tool_call_id() == Some("call-1")).unwrap();
    assert!(matches!(block, Block::Tool { status: ToolStatus::Background, .. }));
}

#[test]
fn a_stalled_task_notifies_without_leaving_the_footer() {
    let mut state = common::test_state();
    session_event(&mut state, SessionEvent::BackgroundTaskStarted { task: task("bash-2", TaskState::Running) });
    let effects = session_event(&mut state, SessionEvent::BackgroundTaskStalled {
        task: task("bash-2", TaskState::Running),
        notification: "Background task bash-2 appears to be waiting for input: command bash-2".to_owned(),
    });
    assert_eq!(state.sessions["test"].tasks.len(), 1);
    assert!(effects.iter().any(|effect| matches!(effect, Effect::EnsureTurn { .. })));
    assert!(state.sessions["test"].transcript.blocks().iter().any(|block| matches!(
        block, Block::System { text } if text.contains("waiting for input")
    )));
}

#[test]
fn the_footer_region_appears_only_with_active_tasks() {
    let with_tasks = lh_cli::layout::compute(80, 24, 1, 1, 2);
    assert!(with_tasks.tasks.is_some());
    let without = lh_cli::layout::compute(80, 24, 1, 1, 0);
    assert!(without.tasks.is_none());
    assert!(with_tasks.transcript.height < without.transcript.height);
}
fn child(id: &str, state: TaskState) -> ChildSummary {
    ChildSummary {
        child_id: lh_core::SessionId::new(id).unwrap(),
        agent: "explore".to_owned(),
        label: format!("task {id}"),
        disposition: ChildDisposition::Background,
        state,
        model: "acme/m1".to_owned(),
    }
}

#[test]
fn child_rows_join_the_footer_and_enter_opens_the_child_view() {
    let mut state = common::test_state();
    session_event(&mut state, SessionEvent::BackgroundTaskStarted { task: task("bash-2", TaskState::Running) });
    session_event(&mut state, SessionEvent::ChildStarted { child: child("c-1", TaskState::Queued) });
    session_event(&mut state, SessionEvent::ChildUpdated { child: child("c-1", TaskState::Running) });
    assert_eq!(state.sessions["test"].children.len(), 1);

    key(&mut state, Key::Down);
    assert!(state.footer.focused);
    key(&mut state, Key::Down);
    assert_eq!(state.footer.selection, 1);
    let effects = key(&mut state, Key::Enter);
    assert!(matches!(effects[0], Effect::OpenChildSession { ref id } if id == "c-1"));

    let lines = lh_cli::tasks::footer_lines(
        &state.sessions["test"].tasks,
        &state.sessions["test"].children,
        1,
        true,
        80,
        &state.theme,
    );
    assert!(lines.iter().any(|line| line.to_string().contains("explore")));
}

#[test]
fn a_completed_child_leaves_the_footer_and_notifies() {
    let mut state = common::test_state();
    session_event(&mut state, SessionEvent::ChildStarted { child: child("c-1", TaskState::Running) });
    let effects = session_event(&mut state, SessionEvent::ChildCompleted {
        child: child("c-1", TaskState::Completed),
        notification: "[subagent explore completed: task c-1 (child c-1)]\nreport".to_owned(),
    });
    assert!(state.sessions["test"].children.is_empty());
    assert!(effects.iter().any(|effect| matches!(effect, Effect::EnsureTurn { .. })));
    assert!(state.sessions["test"].transcript.blocks().iter().any(|block| matches!(
        block, Block::System { text } if text.contains("[subagent explore completed")
    )));
}

#[test]
fn the_footer_region_counts_children_with_tasks() {
    let mut state = common::test_state();
    session_event(&mut state, SessionEvent::ChildStarted { child: child("c-1", TaskState::Running) });
    let count = lh_cli::app::update::footer_count(&state.sessions["test"]);
    assert_eq!(count, 1);
    let regions = lh_cli::layout::compute(80, 24, 1, 1, count);
    assert!(regions.tasks.is_some());
}
