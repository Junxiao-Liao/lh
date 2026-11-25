#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{future::Future, pin::Pin, sync::Arc, thread, time::Duration};

use lh_core::NullEventSink;
use lh_core::{
    bootstrap,
    testing::entry_tree::{EntryKind, payload_text},
    testing::provider::ModelMessage,
    testing::session::turn_loop::SessionCapabilities,
    testing::store::TimestampMs,
    testing::tools::{
        FailClosedReviewer, ToolRegistry, UnavailableAnswerer, payload_tool_call,
        payload_tool_result,
    },
};

use super::harness::{ChildProcess, Fixture, ResponseStub, wait_for};

pub(crate) type Check = (
    &'static str,
    fn() -> Pin<Box<dyn Future<Output = Result<(), String>>>>,
);

pub(crate) const CHECKS: [Check; 4] = [
    ("killed owner loses no admitted input", || {
        Box::pin(killed_owner_loses_no_admitted_input())
    }),
    ("mid-turn kill leaves an honest incomplete turn", || {
        Box::pin(mid_turn_kill_leaves_an_honest_incomplete_turn())
    }),
    (
        "a crashed tool turn resumes with a durable lost result",
        || Box::pin(a_crashed_tool_turn_resumes_with_a_durable_lost_result()),
    ),
    ("a second process is refused while the owner holds", || {
        Box::pin(a_second_process_is_refused_while_the_owner_holds())
    }),
];

fn clock(start: i64) -> impl FnMut() -> TimestampMs {
    let mut next = start;
    move || {
        next += 1;
        TimestampMs(next)
    }
}

async fn a_second_process_is_refused_while_the_owner_holds() -> Result<(), String> {
    let fixture = Fixture::new();
    let mut holder = ChildProcess::spawn(&fixture, "hold", "holder");
    wait_for(&fixture.signal("holder/ready"), "holder ready");
    let attempt = bootstrap::open_runner(
        &fixture.root,
        bootstrap::open_project_database(&fixture.root),
        &fixture.id,
        SessionCapabilities {
            provider: Arc::new(ResponseStub::new("unused")),
            reviewer: Arc::new(FailClosedReviewer),
            answerer: Arc::new(UnavailableAnswerer),
            asker: Arc::new(lh_core::UnavailableAsker),
            tools: ToolRegistry::new(),
            extensions: None,
            events: Arc::new(NullEventSink),
            model: "stub".to_owned(),
            thinking: 0.0,
            configuration: lh_core::SharedConfiguration::new(lh_core::Configuration::default()),
            catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&std::env::temp_dir().join("lh-absent-catalog"))),
            apply_provider: None,
            apply_model: None,
            provider_factory: None,
        },
        TimestampMs(50),
    )
    .await;
    let refusal = match attempt {
        Ok(_) => return Err("a second process opened the session the holder owns".into()),
        Err(error) => error.to_string(),
    };
    if !refusal.contains("lock") {
        return Err(format!("the refusal must name the file lock: {refusal}"));
    }
    holder.stop();
    let runner = bootstrap::open_runner(
        &fixture.root,
        bootstrap::open_project_database(&fixture.root),
        &fixture.id,
        SessionCapabilities {
            provider: Arc::new(ResponseStub::new("unused")),
            reviewer: Arc::new(FailClosedReviewer),
            answerer: Arc::new(UnavailableAnswerer),
            asker: Arc::new(lh_core::UnavailableAsker),
            tools: ToolRegistry::new(),
            extensions: None,
            events: Arc::new(NullEventSink),
            model: "stub".to_owned(),
            thinking: 0.0,
            configuration: lh_core::SharedConfiguration::new(lh_core::Configuration::default()),
            catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&std::env::temp_dir().join("lh-absent-catalog"))),
            apply_provider: None,
            apply_model: None,
            provider_factory: None,
        },
        TimestampMs(60),
    )
    .await
    .map_err(|error| error.to_string())?;
    drop(runner);
    Ok(())
}

async fn killed_owner_loses_no_admitted_input() -> Result<(), String> {
    let fixture = Fixture::new();
    let mut holder = ChildProcess::spawn(&fixture, "hold", "holder");
    wait_for(&fixture.signal("holder/ready"), "holder ready");
    holder.stop();
    let pending: Vec<String> = fixture
        .inputs()
        .await
        .pending_inputs_after(None, 10.try_into().unwrap())
        .await
        .unwrap()
        .iter()
        .map(|input| payload_text(&input.payload).unwrap().to_owned())
        .collect();
    if pending != ["crash-input"] {
        return Err(format!("admitted input lost after kill: {pending:?}"));
    }
    let stub = ResponseStub::new("resumed reply");
    let runner = bootstrap::open_runner(
        &fixture.root,
        bootstrap::open_project_database(&fixture.root),
        &fixture.id,
        SessionCapabilities {
            provider: Arc::new(stub.clone()),
            reviewer: Arc::new(FailClosedReviewer),
            answerer: Arc::new(UnavailableAnswerer),
            asker: Arc::new(lh_core::UnavailableAsker),
            tools: ToolRegistry::new(),
            extensions: None,
            events: Arc::new(NullEventSink),
            model: "stub".to_owned(),
            thinking: 0.0,
            configuration: lh_core::SharedConfiguration::new(lh_core::Configuration::default()),
            catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&std::env::temp_dir().join("lh-absent-catalog"))),
            apply_provider: None,
            apply_model: None,
            provider_factory: None,
        },
        TimestampMs(50),
    )
    .await
    .map_err(|error| error.to_string())?;
    let completed = runner
        .run_turns(&mut clock(100))
        .await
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

async fn mid_turn_kill_leaves_an_honest_incomplete_turn() -> Result<(), String> {
    let fixture = Fixture::new();
    let mut child = ChildProcess::spawn(&fixture, "blocked", "child");
    wait_for(&fixture.signal("child/ready"), "child ready");
    wait_for(&fixture.signal("child/in-turn"), "child in turn");
    child.stop();
    let entries = fixture
        .entries()
        .await
        .entries_after(None, 10.try_into().unwrap())
        .await
        .unwrap();
    if entries.len() != 1 || entries[0].kind != EntryKind::UserMessage {
        return Err(format!(
            "expected exactly one dangling user entry after mid-turn kill: {entries:?}"
        ));
    }
    let text = payload_text(&entries[0].payload).map_err(|error| error.to_string())?;
    if text != "mid-turn" {
        return Err(format!("dangling entry carries wrong text: {text:?}"));
    }
    if !fixture
        .inputs()
        .await
        .pending_inputs_after(None, 10.try_into().unwrap())
        .await
        .unwrap()
        .is_empty()
    {
        return Err("mid-turn input was not claimed before the kill".into());
    }

    let stub = ResponseStub::new("resumed reply");
    let runner = bootstrap::open_runner(
        &fixture.root,
        bootstrap::open_project_database(&fixture.root),
        &fixture.id,
        SessionCapabilities {
            provider: Arc::new(stub.clone()),
            reviewer: Arc::new(FailClosedReviewer),
            answerer: Arc::new(UnavailableAnswerer),
            asker: Arc::new(lh_core::UnavailableAsker),
            tools: ToolRegistry::new(),
            extensions: None,
            events: Arc::new(NullEventSink),
            model: "stub".to_owned(),
            thinking: 0.0,
            configuration: lh_core::SharedConfiguration::new(lh_core::Configuration::default()),
            catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&std::env::temp_dir().join("lh-absent-catalog"))),
            apply_provider: None,
            apply_model: None,
            provider_factory: None,
        },
        TimestampMs(50),
    )
    .await
    .map_err(|error| error.to_string())?;
    runner
        .submit("after-resume", TimestampMs(60))
        .await
        .map_err(|error| error.to_string())?;
    let completed = runner
        .run_turns(&mut clock(100))
        .await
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
    let entries = fixture
        .entries()
        .await
        .entries_after(None, 10.try_into().unwrap())
        .await
        .unwrap();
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

async fn a_crashed_tool_turn_resumes_with_a_durable_lost_result() -> Result<(), String> {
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
    let entries = fixture
        .entries()
        .await
        .entries_after(None, 10.try_into().unwrap())
        .await
        .unwrap();
    let kinds: Vec<EntryKind> = entries.iter().map(|entry| entry.kind).collect();
    if kinds != [EntryKind::UserMessage, EntryKind::ToolCall] {
        return Err(format!(
            "expected only a user message and a dangling call after the crash: {kinds:?}"
        ));
    }

    let stub = ResponseStub::new("resumed reply");
    let runner = bootstrap::open_runner(
        &fixture.root,
        bootstrap::open_project_database(&fixture.root),
        &fixture.id,
        SessionCapabilities {
            provider: Arc::new(stub.clone()),
            reviewer: Arc::new(FailClosedReviewer),
            answerer: Arc::new(UnavailableAnswerer),
            asker: Arc::new(lh_core::UnavailableAsker),
            tools: ToolRegistry::new(),
            extensions: None,
            events: Arc::new(NullEventSink),
            model: "stub".to_owned(),
            thinking: 0.0,
            configuration: lh_core::SharedConfiguration::new(lh_core::Configuration::default()),
            catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&std::env::temp_dir().join("lh-absent-catalog"))),
            apply_provider: None,
            apply_model: None,
            provider_factory: None,
        },
        TimestampMs(50),
    )
    .await
    .map_err(|error| error.to_string())?;
    runner
        .submit("after-resume", TimestampMs(60))
        .await
        .map_err(|error| error.to_string())?;
    let completed = runner
        .run_turns(&mut clock(100))
        .await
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
            ModelMessage::AssistantReasoning { .. } => "reasoning".to_owned(),
            ModelMessage::AssistantToolCall { call } => {
                format!("call: {} {}", call.tool_name, call.call_id)
            }
            ModelMessage::ToolResult { call_id, text, .. } => format!("result: {call_id} {text}"),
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

    let entries = fixture
        .entries()
        .await
        .entries_after(None, 10.try_into().unwrap())
        .await
        .unwrap();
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
    if lost.execution_outcome != lh_core::testing::tools::ExecutionOutcome::Unknown
        || lost.effect_outcome != lh_core::testing::tools::EffectOutcome::Possible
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
