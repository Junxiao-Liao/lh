#![allow(clippy::unwrap_used, clippy::expect_used)]

use lh_core::{
    provider::Role,
    session_runner::{SessionRunner, payload_text},
    session_store::{EntryKind, TimestampMs},
};

use super::harness::{ChildProcess, Fixture, ResponseStub, read_signal, wait_for};

pub(crate) type Check<'a> = (&'a str, fn() -> Result<(), String>);

pub(crate) const CHECKS: [Check<'static>; 3] = [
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
        &fixture.sessions,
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
    let seen: Vec<(Role, String)> = requests[0]
        .messages
        .iter()
        .map(|message| (message.role, message.text.clone()))
        .collect();
    if seen != [(Role::User, "crash-input".into())] {
        return Err(format!("resumed request missed the input: {seen:?}"));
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
        &fixture.sessions,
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
    let seen: Vec<(Role, String)> = requests[0]
        .messages
        .iter()
        .map(|message| (message.role, message.text.clone()))
        .collect();
    if seen
        != [
            (Role::User, "mid-turn".into()),
            (Role::User, "after-resume".into()),
        ]
    {
        return Err(format!(
            "resumed request must contain both user messages: {seen:?}"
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
