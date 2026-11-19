#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use lh_cli::app::state::EngineMessage;
use lh_cli::app::update::{Event, update};
use lh_cli::approval::{ApprovalRequest, ApprovalView};
use lh_cli::transcript::{Block, ToolStatus};
use lh_core::{
    Action, ExecutionLocation, GrantScope, MemoryWriteAction, SessionEvent, ToolOutcome,
};

fn session_event(state: &mut lh_cli::app::state::AppState, event: SessionEvent) {
    update(
        state,
        Event::Engine(EngineMessage::Session {
            session: "test".to_owned(),
            event,
        }),
    );
}

fn stored(call_id: &str, tool_name: &str, outcome: ToolOutcome, output: Option<&str>) -> SessionEvent {
    SessionEvent::ToolResultStored {
        ordinal: lh_core::EntryOrdinal(2),
        call_id: call_id.to_owned(),
        tool_name: tool_name.to_owned(),
        outcome,
        bounded_output: output.map(str::to_owned),
        output_file: None,
        duration_ms: 5,
    }
}

#[test]
fn a_memory_write_notice_renders_as_a_system_row() {
    let mut state = common::test_state();
    session_event(
        &mut state,
        SessionEvent::ToolCallStarted {
            ordinal: lh_core::EntryOrdinal(1),
            call_id: "call-1".to_owned(),
            tool_name: "memory".to_owned(),
            operation: "remember".to_owned(),
        },
    );
    session_event(
        &mut state,
        stored("call-1", "memory", ToolOutcome::Completed, Some("Memory saved: One database per session")),
    );

    let blocks = state.sessions["test"].transcript.blocks();
    assert!(blocks.iter().any(|block| matches!(
        block,
        Block::System { text } if text == "Memory saved: One database per session"
    )));
    assert!(blocks.iter().any(|block| matches!(
        block,
        Block::Tool { tool_name, status: ToolStatus::Completed, .. } if tool_name == "memory"
    )));
}

#[test]
fn other_tools_and_refused_memory_writes_keep_their_tool_row_only() {
    let mut state = common::test_state();
    for (call_id, tool_name) in [("call-1", "bash"), ("call-2", "memory")] {
        session_event(
            &mut state,
            SessionEvent::ToolCallStarted {
                ordinal: lh_core::EntryOrdinal(1),
                call_id: call_id.to_owned(),
                tool_name: tool_name.to_owned(),
                operation: "run".to_owned(),
            },
        );
    }
    session_event(
        &mut state,
        stored("call-1", "bash", ToolOutcome::Completed, Some("done")),
    );
    session_event(
        &mut state,
        stored("call-2", "memory", ToolOutcome::Rejected, Some("the action was not run")),
    );

    let blocks = state.sessions["test"].transcript.blocks();
    assert!(!blocks.iter().any(|block| matches!(block, Block::System { .. })));
    assert!(blocks.iter().any(|block| matches!(
        block,
        Block::Tool { tool_name, status: ToolStatus::Rejected, .. } if tool_name == "memory"
    )));
}

#[test]
fn a_failed_memory_rebuild_renders_as_a_system_row() {
    let mut state = common::test_state();
    session_event(
        &mut state,
        SessionEvent::MemoryRebuildFailed {
            message: "rebuild memory index on /work/.agents/memory/MEMORY.md failed".to_owned(),
        },
    );

    let blocks = state.sessions["test"].transcript.blocks();
    assert!(blocks.iter().any(|block| matches!(
        block,
        Block::System { text } if text.starts_with("memory index rebuild failed: rebuild memory index")
    )));
}

#[test]
fn the_approval_modal_names_the_memory_write_and_its_title() {
    let request = ApprovalRequest {
        action: Action::MemoryWrite(MemoryWriteAction {
            path: "/work/.agents/memory/entries/one.md".into(),
            entry_text: "---\ntitle: One database per session\ntype: fact\n---\n\nbody\n".to_owned(),
        }),
        reason: "review the entry".to_owned(),
        location: ExecutionLocation::Host,
        scopes: vec![GrantScope::Once],
    };
    let view = ApprovalView::new(&request);
    assert!(view.action_line.contains("memory write /work/.agents/memory/entries/one.md"));
    assert!(view.action_line.contains("One database per session"));
    assert_eq!(view.selection.len(), 2);
    assert_eq!(view.answer(), lh_core::Answer::Reject);
}