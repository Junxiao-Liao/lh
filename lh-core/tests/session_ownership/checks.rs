#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{thread, time::Duration};

use lh_core::{
    provider::ModelMessage,
    session_runner::{SessionRunner, payload_text},
    session_store::{EntryKind, TimestampMs},
    tools::{payload_tool_call, payload_tool_result},
};

use super::harness::{ChildProcess, Fixture, ResponseStub, read_signal, wait_for};

pub(crate) type Check<'a> = (&'a str, fn() -> Result<(), String>);

pub(crate) const CHECKS: [Check<'static>; 4] = [
    (
        "cross-owner submission is refused",
        cross_owner_submission_is_refused,
    ),
    (
        "killed owner loses no admitted input",
        killed_owner_loses_no_admitted_input,
    ),
    (
        "mid-turn kill leaves an honest incomplete turn",
        mid_turn_kill_leaves_an_honest_incomplete_turn,
    ),
    (
        "a crashed tool turn resumes with a durable lost result",
        a_crashed_tool_turn_resumes_with_a_durable_lost_result,
    ),
];

fn clock(start: i64) -> impl FnMut() -> TimestampMs {
    let mut next = start;
    move || {
        next += 1;
        TimestampMs(next)
    }
}

fn cross_owner_submission_is_refused() -> Result<(), String> {
    let fixture = Fixture::new();
    let mut holder = ChildProcess::spawn(&fixture, "hold", "holder");
    wait_for(&fixture.signal("holder/ready"), "holder ready");
    let mut probe = ChildProcess::spawn(&fixture, "probe", "probe");
    wait_for(&fixture.signal("probe/result"), "probe outcome");
    let outcome = read_signal(&fixture.signal("probe/result"))?;
    probe.stop();
    holder.stop();
    if outcome == "busy" {
        Ok(())
    } else {
        Err(format!("cross-owner submission was not refused: {outcome}"))
    }
}

fn killed_owner_loses_no_admitted_input() -> Result<(), String> {
    let fixture = Fixture::new();
    let mut holder = ChildProcess::spawn(&fixture, "hold", "holder");
    wait_for(&fixture.signal("holder/ready"), "holder ready");
    holder.stop();
    let store = fixture.store();
    let pending: Vec<String> = store
        .pending_inputs_after(None, 10.try_into().unwrap())
        .unwrap()
        .iter()
        .map(|input| payload_text(&input.payload).unwrap().to_owned())
        .collect();
    drop(store);
    if pending != ["crash-input"] {
        return Err(format!("admitted input lost after kill: {pending:?}"));
    }
    let stub = ResponseStub::new("resumed reply");
    let mut runner = SessionRunner::open(
        &fixture.root,
        &fixture.id,
        Box::new(stub.clone()),
        TimestampMs(50),
    )
    .map_err(|error| error.to_string())?;
    let completed = runner
        .run_turns(&mut clock(100))
        .map_err(|error| error.to_string())?;
    if completed.len() != 1 {
        return Err(format!(
            "expected one resumed turn, got {}",
            completed.len()
        ));
    }
    let user =
        payload_text(&completed[0].user_entries[0].payload).map_err(|error| error.to_string())?;
    if user != "crash-input" {
        return Err(format!("resumed turn claimed the wrong input: {user:?}"));
    }
    let requests = stub.requests();
    if requests[0].messages
        != vec![ModelMessage::User {
            text: "crash-input".into(),
        }]
    {
        return Err(format!(
            "resumed request missed the input: {:#?}",
            requests[0].messages
        ));
    }
    Ok(())
}

fn mid_turn_kill_leaves_an_honest_incomplete_turn() -> Result<(), String> {
    let fixture = Fixture::new();
    let mut child = ChildProcess::spawn(&fixture, "blocked", "child");
    wait_for(&fixture.signal("child/ready"), "child ready");
    wait_for(&fixture.signal("child/in-turn"), "child in turn");
    child.stop();
    let store = fixture.store();
    let entries = store.entries_after(None, 10.try_into().unwrap()).unwrap();
    if entries.len() != 1 || entries[0].kind != EntryKind::UserMessage {
        return Err(format!(
            "expected exactly one dangling user entry after mid-turn kill: {entries:?}"
        ));
    }
    let text = payload_text(&entries[0].payload).map_err(|error| error.to_string())?;
    if text != "mid-turn" {
        return Err(format!("dangling entry carries wrong text: {text:?}"));
    }
    if !store
        .pending_inputs_after(None, 10.try_into().unwrap())
        .unwrap()
        .is_empty()
    {
        return Err("mid-turn input was not claimed before the kill".into());
    }
    drop(store);

    let stub = ResponseStub::new("resumed reply");
    let mut runner = SessionRunner::open(
        &fixture.root,
        &fixture.id,
        Box::new(stub.clone()),
        TimestampMs(50),
    )
    .map_err(|error| error.to_string())?;
    runner
        .submit("after-resume", TimestampMs(60))
        .map_err(|error| error.to_string())?;
    let completed = runner
        .run_turns(&mut clock(100))
        .map_err(|error| error.to_string())?;
    if completed.len() != 1 {
        return Err(format!(
            "expected one resumed turn, got {}",
            completed.len()
        ));
    }
    let requests = stub.requests();
    if requests[0].messages
        != vec![
            ModelMessage::User {
                text: "mid-turn".into(),
            },
            ModelMessage::User {
                text: "after-resume".into(),
            },
        ]
    {
        return Err(format!(
            "resumed request must contain both user messages: {:#?}",
            requests[0].messages
        ));
    }
    let store = fixture.store();
    let entries = store.entries_after(None, 10.try_into().unwrap()).unwrap();
    let kinds: Vec<EntryKind> = entries.iter().map(|entry| entry.kind).collect();
    if kinds
        != [
            EntryKind::UserMessage,
            EntryKind::UserMessage,
            EntryKind::AssistantMessage,
            EntryKind::TurnBoundary,
        ]
    {
        return Err(format!("unexpected transcript after resume: {kinds:?}"));
    }
    Ok(())
}

fn a_crashed_tool_turn_resumes_with_a_durable_lost_result() -> Result<(), String> {
    let fixture = Fixture::new();
    let mut child = ChildProcess::spawn(&fixture, "tool-crash", "child");
    wait_for(&fixture.signal("child/ready"), "child ready");
    wait_for(
        &fixture.signal("child/called"),
        "provider issued the tool call",
    );
    thread::sleep(Duration::from_millis(300));
    child.stop();
    wait_for(
        &fixture.signal("child/marker"),
        "the orphaned command finished its side effect",
    );
    let store = fixture.store();
    let entries = store.entries_after(None, 10.try_into().unwrap()).unwrap();
    let kinds: Vec<EntryKind> = entries.iter().map(|entry| entry.kind).collect();
    if kinds != [EntryKind::UserMessage, EntryKind::ToolCall] {
        return Err(format!(
            "expected only a user message and a dangling call after the crash: {kinds:?}"
        ));
    }
    drop(store);

    let stub = ResponseStub::new("resumed reply");
    let mut runner = SessionRunner::open(
        &fixture.root,
        &fixture.id,
        Box::new(stub.clone()),
        TimestampMs(50),
    )
    .map_err(|error| error.to_string())?;
    runner
        .submit("after-resume", TimestampMs(60))
        .map_err(|error| error.to_string())?;
    let completed = runner
        .run_turns(&mut clock(100))
        .map_err(|error| error.to_string())?;
    if completed.len() != 1 {
        return Err(format!(
            "expected one resumed turn, got {}",
            completed.len()
        ));
    }
    let requests = stub.requests();
    let described: Vec<String> = requests[0]
        .messages
        .iter()
        .map(|message| match message {
            ModelMessage::User { text } => format!("user: {text}"),
            ModelMessage::Assistant { text } => format!("assistant: {text}"),
            ModelMessage::AssistantToolCall { call } => {
                format!("call: {} {}", call.tool_name, call.call_id)
            }
            ModelMessage::ToolResult { call_id, text } => format!("result: {call_id} {text}"),
        })
        .collect();
    if described.len() != 4
        || described[0] != "user: run the command"
        || described[1] != "call: bash call-1"
        || !described[2].starts_with("result: call-1")
        || described[3] != "user: after-resume"
    {
        return Err(format!(
            "resumed request misrepresents the lost result: {described:?}"
        ));
    }

    let store = fixture.store();
    let entries = store.entries_after(None, 10.try_into().unwrap()).unwrap();
    let kinds: Vec<EntryKind> = entries.iter().map(|entry| entry.kind).collect();
    if kinds
        != [
            EntryKind::UserMessage,
            EntryKind::ToolCall,
            EntryKind::ToolResult,
            EntryKind::UserMessage,
            EntryKind::AssistantMessage,
            EntryKind::TurnBoundary,
        ]
    {
        return Err(format!("unexpected transcript after resume: {kinds:?}"));
    }
    let lost = payload_tool_result(&entries[2].payload).map_err(|error| error.to_string())?;
    if lost.execution_outcome != lh_core::tools::ExecutionOutcome::Unknown
        || lost.effect_outcome != lh_core::tools::EffectOutcome::Possible
    {
        return Err(format!(
            "the lost result must claim unknown execution and possible effects: {lost:?}"
        ));
    }
    if !lost
        .bounded_output
        .as_deref()
        .unwrap_or_default()
        .contains("was lost when the owning process stopped")
    {
        return Err(format!(
            "the lost result must explain the loss: {:?}",
            lost.bounded_output
        ));
    }
    let call = payload_tool_call(&entries[1].payload).map_err(|error| error.to_string())?;
    if call.call_id != lost.call_id {
        return Err(format!(
            "the lost result must pair its crashed call: {} vs {}",
            call.call_id, lost.call_id
        ));
    }
    Ok(())
}
