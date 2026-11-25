#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::{AtomicU64, Ordering}},
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::{
    EventSink, ModelResponse, PlanEntry, PlanEntryPriority, PlanEntryStatus, Provider, SessionEvent,
    SessionRunner, ToolCall, ToolOutcome, ToolRegistry,
    bootstrap,
    testing::project_state::ensure_state_tree,
    testing::provider::{ModelRequest, ProviderError},
    testing::session::turn_loop::{ContextReason, LiveContexts, SessionCapabilities},
    testing::session_plan::SessionPlan,
    testing::store::{SessionId, TimestampMs},
    testing::tools::{FailClosedReviewer, UnavailableAnswerer},
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    root: PathBuf,
    id: SessionId,
}

impl Fixture {
    fn new() -> Self {
        Self::with_id("plan")
    }

    fn with_id(name: &str) -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("lh-plan-{}-{time}-{serial}", std::process::id()));
        fs::create_dir(&root).unwrap();
        ensure_state_tree(&root).unwrap();
        Self {
            root,
            id: SessionId::new(name).unwrap(),
        }
    }

    async fn runner(
        &self,
        provider: ScriptedProvider,
        events: Arc<dyn EventSink>,
    ) -> SessionRunner {
        bootstrap::open_runner(
            &self.root,
            bootstrap::open_project_database(&self.root),
            &self.id,
            SessionCapabilities {
                provider: Arc::new(provider),
                reviewer: Arc::new(FailClosedReviewer),
                answerer: Arc::new(UnavailableAnswerer),
                asker: Arc::new(lh_core::UnavailableAsker),
                tools: ToolRegistry::new(),
                extensions: None,
                events,
                model: "stub/one".to_owned(),
                thinking: 0.0,
                configuration: lh_core::SharedConfiguration::new(lh_core::Configuration::default()),
                catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&std::env::temp_dir().join("lh-absent-catalog"))),
                apply_provider: None,
                apply_model: None,
                provider_factory: None,
            },
            TimestampMs(1),
        )
        .await
        .unwrap()
    }

    fn sessions_directory(&self) -> PathBuf {
        lh_core::sessions_directory(&self.root)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn clock(start: i64) -> impl FnMut() -> TimestampMs {
    let mut next = start;
    move || {
        next += 1;
        TimestampMs(next)
    }
}

#[derive(Clone)]
struct RecordingSink {
    events: Arc<Mutex<Vec<SessionEvent>>>,
}

impl RecordingSink {
    fn new() -> Self {
        Self {
            events: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn events(&self) -> Vec<SessionEvent> {
        self.events.lock().unwrap().clone()
    }

    fn plan_updates(&self) -> Vec<Vec<PlanEntry>> {
        self.events()
            .iter()
            .filter_map(|event| match event {
                SessionEvent::PlanUpdated { entries } => Some(entries.clone()),
                _ => None,
            })
            .collect()
    }
}

impl EventSink for RecordingSink {
    fn emit(&self, event: SessionEvent) {
        self.events.lock().unwrap().push(event);
    }
}

struct MidTurnEdit {
    runner: Arc<SessionRunner>,
    entries: Vec<PlanEntry>,
}

#[derive(Clone)]
struct ScriptedProvider {
    responses: Arc<Mutex<VecDeque<ModelResponse>>>,
    requests: Arc<Mutex<Vec<ModelRequest>>>,
    mid_turn_edit: Arc<Mutex<Option<MidTurnEdit>>>,
}

impl ScriptedProvider {
    fn new(responses: Vec<ModelResponse>) -> Self {
        Self {
            responses: Arc::new(Mutex::new(responses.into())),
            requests: Arc::new(Mutex::new(Vec::new())),
            mid_turn_edit: Arc::new(Mutex::new(None)),
        }
    }

    fn requests(&self) -> Vec<ModelRequest> {
        self.requests.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl Provider for ScriptedProvider {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        let ordinal = {
            let mut requests = self.requests.lock().unwrap();
            requests.push(request.clone());
            requests.len()
        };
        let edit = if ordinal == 2 {
            self.mid_turn_edit.lock().unwrap().take()
        } else {
            None
        };
        if let Some(edit) = edit {
            edit.runner.set_plan(edit.entries, TimestampMs(500)).await.unwrap();
        }
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| ProviderError::new("script exhausted"))
    }
}

fn reply(text: &str) -> ModelResponse {
    ModelResponse {
        text: Some(text.to_owned()),
        tool_calls: Vec::new(),
        usage: None,
        ..Default::default()
    }
}

fn plan_call(call_id: &str, entries: serde_json::Value) -> ModelResponse {
    ModelResponse {
        text: None,
        tool_calls: vec![ToolCall {
            call_id: call_id.to_owned(),
            tool_name: "plan".to_owned(),
            arguments: serde_json::json!({ "entries": entries }).to_string(),
        }],
        usage: None,
        ..Default::default()
    }
}

fn entry(content: &str, status: &str, priority: &str) -> serde_json::Value {
    serde_json::json!({ "content": content, "status": status, "priority": priority })
}

fn plan_entry(content: &str, status: PlanEntryStatus, priority: PlanEntryPriority) -> PlanEntry {
    PlanEntry {
        content: content.to_owned(),
        priority,
        status,
    }
}

fn workspace_files(root: &Path) -> Vec<PathBuf> {
    let state = lh_core::sessions_directory(root)
        .strip_prefix(root)
        .unwrap()
        .components()
        .next()
        .unwrap()
        .as_os_str()
        .to_owned();
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(directory) = stack.pop() {
        for entry in fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path.strip_prefix(root).unwrap().components().next().unwrap().as_os_str() == state {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

#[tokio::test]
async fn the_plan_tool_round_trips_through_the_store_and_streams() {
    let fixture = Fixture::new();
    let first = vec![
        entry("survey", "pending", "high"),
        entry("implement", "pending", "medium"),
    ];
    let second = vec![
        entry("survey", "completed", "high"),
        entry("implement", "in_progress", "medium"),
    ];
    let provider = ScriptedProvider::new(vec![
        plan_call("call-1", serde_json::Value::Array(first.clone())),
        plan_call("call-2", serde_json::Value::Array(second.clone())),
        reply("done"),
    ]);
    let sink = RecordingSink::new();
    let runner = fixture.runner(provider.clone(), Arc::new(sink.clone())).await;
    runner.submit("plan the work", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();

    let stored = runner.plan().await.unwrap();
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0], plan_entry("survey", PlanEntryStatus::Completed, PlanEntryPriority::High));
    assert_eq!(stored[1], plan_entry("implement", PlanEntryStatus::InProgress, PlanEntryPriority::Medium));

    let updates = sink.plan_updates();
    assert_eq!(updates.len(), 2);
    assert_eq!(updates[0][0].status, PlanEntryStatus::Pending);
    assert_eq!(updates[1], stored);

    let requests = provider.requests();
    let plan_tool = requests[0]
        .tools
        .iter()
        .find(|tool| tool.name == "plan")
        .expect("plan tool must be registered");
    assert!(plan_tool.description.contains("mark an entry in_progress when starting it"));
    assert!(plan_tool.description.contains("at most one entry in_progress"));
    assert!(plan_tool.description.contains("mark entries completed when done"));
    assert!(requests[0].system.iter().all(|section| !section.starts_with("Current session plan.")));
    fn plan_section(request: &lh_core::ModelRequest) -> &str {
        request
            .system
            .iter()
            .find(|section| section.starts_with("Current session plan."))
            .map(String::as_str)
            .expect("plan section must be present")
    }
    assert!(plan_section(&requests[1]).contains("- [pending] (high) survey"));
    assert!(plan_section(&requests[2]).contains("- [completed] (high) survey"));
    assert!(plan_section(&requests[2]).contains("- [in_progress] (medium) implement"));

    let outcomes: Vec<ToolOutcome> = sink
        .events()
        .iter()
        .filter_map(|event| match event {
            SessionEvent::ToolResultStored { tool_name, outcome, .. } if tool_name == "plan" => {
                Some(*outcome)
            }
            _ => None,
        })
        .collect();
    assert_eq!(outcomes, vec![ToolOutcome::Completed, ToolOutcome::Completed]);
}

#[tokio::test]
async fn a_user_edit_mid_turn_steers_the_next_request_and_is_not_lost() {
    let fixture = Fixture::new();
    let model_list = vec![entry("model step", "in_progress", "medium")];
    let user_list = vec![
        plan_entry("user direction", PlanEntryStatus::Pending, PlanEntryPriority::High),
    ];
    let provider = ScriptedProvider::new(vec![
        plan_call("call-1", serde_json::Value::Array(model_list)),
        reply("ok"),
        reply("next"),
    ]);
    let sink = RecordingSink::new();
    let runner = Arc::new(fixture.runner(provider.clone(), Arc::new(sink.clone())).await);
    *provider.mid_turn_edit.lock().unwrap() = Some(MidTurnEdit {
        runner: Arc::clone(&runner),
        entries: user_list.clone(),
    });

    runner.submit("start", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();

    assert_eq!(runner.plan().await.unwrap(), user_list);
    let requests = provider.requests();
    assert!(requests[1].system.iter().any(|s| s.contains("model step")));

    runner.submit("continue", TimestampMs(600)).await.unwrap();
    runner.run_turns(&mut clock(700)).await.unwrap();
    let requests = provider.requests();
    assert!(requests[2].system.iter().any(|s| s.contains("- [pending] (high) user direction")));
    assert!(requests[2].system.iter().all(|s| !s.contains("model step")));

    let updates = sink.plan_updates();
    assert_eq!(updates.len(), 2);
    assert_eq!(updates[1], user_list);
}

#[tokio::test]
async fn the_plan_survives_resume() {
    let fixture = Fixture::new();
    let provider = ScriptedProvider::new(vec![
        plan_call("call-1", serde_json::Value::Array(vec![entry("persist", "pending", "medium")])),
        reply("planned"),
    ]);
    let runner = fixture.runner(provider, Arc::new(lh_core::NullEventSink)).await;
    runner.submit("plan", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    runner.end_session().await;
    drop(runner);

    let provider = ScriptedProvider::new(vec![reply("resumed")]);
    let runner = fixture.runner(provider.clone(), Arc::new(lh_core::NullEventSink)).await;
    assert_eq!(runner.plan().await.unwrap().len(), 1);
    runner.submit("continue", TimestampMs(100)).await.unwrap();
    runner.run_turns(&mut clock(110)).await.unwrap();
    assert!(provider.requests()[0].system.iter().any(|s| s.contains("persist")));
}

#[tokio::test]
async fn the_plan_survives_a_compaction_context_start() {
    let fixture = Fixture::new();
    let provider = ScriptedProvider::new(vec![
        plan_call("call-1", serde_json::Value::Array(vec![entry("survive compaction", "pending", "medium")])),
        reply("planned"),
    ]);
    let runner = fixture.runner(provider, Arc::new(lh_core::NullEventSink)).await;
    runner.submit("plan", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    let page = runner
        .history_page(None, std::num::NonZeroU16::new(100).unwrap())
        .await
        .unwrap();
    let assistant = page
        .iter()
        .rev()
        .find(|entry| entry.kind == lh_core::EntryKind::AssistantMessage)
        .unwrap()
        .ordinal;
    runner.end_session().await;
    drop(runner);

    let database = bootstrap::open_session(&fixture.sessions_directory(), &fixture.id, TimestampMs(90))
        .await
        .unwrap();
    let contexts = LiveContexts::new(&database);
    let open = contexts.open_live_context().await.unwrap().unwrap();
    contexts.complete(open.sequence, TimestampMs(91)).await.unwrap();
    contexts
        .start(assistant, ContextReason::Compaction, TimestampMs(92))
        .await
        .unwrap();
    drop(contexts);
    drop(database);

    let provider = ScriptedProvider::new(vec![reply("after compaction")]);
    let runner = fixture.runner(provider.clone(), Arc::new(lh_core::NullEventSink)).await;
    runner.submit("continue", TimestampMs(100)).await.unwrap();
    runner.run_turns(&mut clock(110)).await.unwrap();
    let request = &provider.requests()[0];
    assert!(request.system.iter().any(|s| s.contains("survive compaction")));
    assert!(!request
        .messages
        .iter()
        .any(|message| matches!(message, lh_core::ModelMessage::User { text } if text == "plan")));
}

#[tokio::test]
async fn a_tree_rewind_leaves_the_plan_unchanged() {
    let fixture = Fixture::new();
    let provider = ScriptedProvider::new(vec![
        plan_call("call-1", serde_json::Value::Array(vec![entry("keep me", "pending", "medium")])),
        reply("planned"),
        reply("after rewind"),
    ]);
    let runner = fixture.runner(provider.clone(), Arc::new(lh_core::NullEventSink)).await;
    runner.submit("plan", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    let page = runner
        .history_page(None, std::num::NonZeroU16::new(100).unwrap())
        .await
        .unwrap();
    let first_user = page
        .iter()
        .find(|entry| entry.kind == lh_core::EntryKind::UserMessage)
        .unwrap()
        .ordinal;

    runner.set_active_leaf(Some(first_user), TimestampMs(90)).await.unwrap();
    let plan = runner.plan().await.unwrap();
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].content, "keep me");

    runner.submit("continue", TimestampMs(100)).await.unwrap();
    runner.run_turns(&mut clock(110)).await.unwrap();
    assert!(provider.requests()[2].system.iter().any(|s| s.contains("keep me")));
    assert_eq!(runner.plan().await.unwrap(), plan);
}

#[tokio::test]
async fn the_plan_copies_to_another_session_and_stays_per_session() {
    let source = Fixture::with_id("source");
    let target = Fixture::with_id("target");
    let provider = ScriptedProvider::new(vec![
        plan_call("call-1", serde_json::Value::Array(vec![entry("copy me", "pending", "high")])),
        reply("planned"),
    ]);
    let runner = source.runner(provider, Arc::new(lh_core::NullEventSink)).await;
    runner.submit("plan", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    runner.end_session().await;
    drop(runner);

    let provider = ScriptedProvider::new(vec![reply("empty")]);
    let runner = target.runner(provider.clone(), Arc::new(lh_core::NullEventSink)).await;
    assert!(runner.plan().await.unwrap().is_empty());
    runner.submit("hello", TimestampMs(30)).await.unwrap();
    runner.run_turns(&mut clock(40)).await.unwrap();
    assert!(provider.requests()[0].system.iter().all(|section| !section.starts_with("Current session plan.")));
    runner.end_session().await;
    drop(runner);

    let source_database = bootstrap::open_session(&source.sessions_directory(), &source.id, TimestampMs(90))
        .await
        .unwrap();
    let target_database = bootstrap::open_session(&target.sessions_directory(), &target.id, TimestampMs(90))
        .await
        .unwrap();
    SessionPlan::new(&source_database)
        .copy_to(&SessionPlan::new(&target_database), TimestampMs(91))
        .await
        .unwrap();
    assert_eq!(SessionPlan::new(&source_database).entries().await.unwrap().len(), 1);
    drop(source_database);
    drop(target_database);

    let provider = ScriptedProvider::new(vec![reply("copied")]);
    let runner = target.runner(provider.clone(), Arc::new(lh_core::NullEventSink)).await;
    runner.submit("continue", TimestampMs(100)).await.unwrap();
    runner.run_turns(&mut clock(110)).await.unwrap();
    assert!(provider.requests()[0].system.iter().any(|s| s.contains("- [pending] (high) copy me")));
}

#[tokio::test]
async fn plan_writes_pass_no_gate_and_touch_no_workspace() {
    let fixture = Fixture::new();
    let before = workspace_files(&fixture.root);
    let provider = ScriptedProvider::new(vec![
        plan_call("call-1", serde_json::Value::Array(vec![entry("no gate", "pending", "medium")])),
        reply("planned"),
    ]);
    let sink = RecordingSink::new();
    let runner = fixture.runner(provider, Arc::new(sink.clone())).await;
    runner.submit("plan", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();

    assert_eq!(runner.plan().await.unwrap().len(), 1);
    assert!(sink.events().iter().any(|event| matches!(
        event,
        SessionEvent::ToolResultStored { tool_name, outcome: ToolOutcome::Completed, .. } if tool_name == "plan"
    )));
    assert_eq!(workspace_files(&fixture.root), before);
}

#[tokio::test]
async fn invalid_arguments_reject_without_writing_and_the_store_stays_usable() {
    let fixture = Fixture::new();
    let provider = ScriptedProvider::new(vec![
        plan_call(
            "call-1",
            serde_json::Value::Array(vec![serde_json::json!({ "content": "bad", "status": "done" })]),
        ),
        plan_call("call-2", serde_json::Value::Array(vec![entry("good", "pending", "medium")])),
        reply("done"),
    ]);
    let sink = RecordingSink::new();
    let runner = fixture.runner(provider, Arc::new(sink.clone())).await;
    runner.submit("plan", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();

    let rejection = sink.events().iter().find_map(|event| match event {
        SessionEvent::ToolResultStored { call_id, outcome, bounded_output, .. } if call_id == "call-1" => {
            Some((*outcome, bounded_output.clone()))
        }
        _ => None,
    });
    let (outcome, message) = rejection.unwrap();
    assert_eq!(outcome, ToolOutcome::Rejected);
    assert!(message.unwrap().contains("entry status must be pending, in_progress or completed"));
    assert!(sink.plan_updates().len() == 1);
    let plan = runner.plan().await.unwrap();
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].content, "good");
}