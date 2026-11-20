#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use lh_cli::app::state::{EngineMessage, Overlay};
use lh_cli::app::update::{Event, update};
use lh_cli::approval::{ApprovalRequest, ApprovalView};
use lh_cli::terminal::{Input, Key};
use lh_core::{Action, Answer, CommandAction, ExecutionLocation, GrantScope};
use tokio::sync::oneshot;

fn approval_request() -> ApprovalRequest {
    ApprovalRequest {
        action: Action::Command(CommandAction {
            command: "rm -rf /tmp/x".to_owned(),
            working_directory: "/tmp".into(),
            location: ExecutionLocation::Host,
        }),
        reason: "mutation".to_owned(),
        location: ExecutionLocation::Host,
        scopes: vec![GrantScope::Once, GrantScope::Session, GrantScope::Project],
    }
}

#[test]
fn the_approval_view_starts_on_deny() {
    let view = ApprovalView::new(&approval_request());
    assert_eq!(view.answer(), Answer::Reject);
    assert_eq!(view.selection.len(), 4);
}

#[test]
fn typing_inserts_into_the_composer() {
    let mut state = common::test_state();
    for character in "hello".chars() {
        update(&mut state, Event::Input(Input::Key(Key::Char(character))));
    }
    assert_eq!(state.active_session().unwrap().composer.text(), "hello");
}

#[test]
fn slash_opens_the_command_menu() {
    let mut state = common::test_state();
    update(&mut state, Event::Input(Input::Key(Key::Char('/'))));
    assert!(state.active_session().unwrap().menu.is_some());
}

#[test]
fn approval_enter_confirms_the_focused_deny() {
    let mut state = common::test_state();
    let (answer_tx, mut answer_rx) = oneshot::channel();
    update(
        &mut state,
        Event::Engine(EngineMessage::Approval { request: approval_request(), answer: answer_tx }),
    );
    assert!(matches!(state.overlay, Some(Overlay::Approval { .. })));
    update(&mut state, Event::Input(Input::Key(Key::Enter)));
    assert_eq!(answer_rx.try_recv().unwrap(), Answer::Reject);
    assert!(state.overlay.is_none());
}

#[test]
fn approval_arrows_move_to_an_allow_scope() {
    let mut state = common::test_state();
    let (answer_tx, mut answer_rx) = oneshot::channel();
    update(
        &mut state,
        Event::Engine(EngineMessage::Approval { request: approval_request(), answer: answer_tx }),
    );
    // deny is last; three ups reach "allow once".
    update(&mut state, Event::Input(Input::Key(Key::Up)));
    update(&mut state, Event::Input(Input::Key(Key::Up)));
    update(&mut state, Event::Input(Input::Key(Key::Up)));
    update(&mut state, Event::Input(Input::Key(Key::Enter)));
    assert_eq!(answer_rx.try_recv().unwrap(), Answer::Once);
}

#[test]
fn approval_esc_rejects() {
    let mut state = common::test_state();
    let (answer_tx, mut answer_rx) = oneshot::channel();
    update(
        &mut state,
        Event::Engine(EngineMessage::Approval { request: approval_request(), answer: answer_tx }),
    );
    update(&mut state, Event::Input(Input::Key(Key::Esc)));
    assert_eq!(answer_rx.try_recv().unwrap(), Answer::Reject);
}

#[test]
fn a_session_event_appends_to_the_transcript() {
    let mut state = common::test_state();
    update(
        &mut state,
        Event::Engine(EngineMessage::Session {
            session: "test".to_owned(),
            event: lh_core::SessionEvent::AssistantMessage {
                ordinal: lh_core::EntryOrdinal(1),
                text: "a reply".to_owned(),
            },
        }),
    );
    assert_eq!(state.active_session().unwrap().transcript.last_assistant_text(), Some("a reply"));
}

#[test]
fn review_diff_opens_the_diff_view_for_a_diff_tool_result() {
    let mut state = common::test_state();
    let session = state.sessions.get_mut("test").unwrap();
    session.transcript.tool_started("c1", "bash", r#"{"command":"git diff"}"#);
    session.transcript.tool_finished(
        "c1",
        lh_cli::transcript::ToolStatus::Completed,
        10,
        Some("--- a/f\n+++ b/f\n@@ -1 +1 @@\n-old\n+new\n".to_owned()),
        None,
    );
    update(&mut state, Event::Input(Input::Key(Key::Ctrl('r'))));
    assert!(matches!(state.overlay, Some(Overlay::Diff { .. })));
}

#[test]
fn review_diff_without_a_diff_reports_it() {
    let mut state = common::test_state();
    update(&mut state, Event::Input(Input::Key(Key::Ctrl('r'))));
    assert!(state.overlay.is_none());
    assert!(state.status_message.is_some());
}