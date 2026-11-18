#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::VecDeque,
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::{
    BashTool, EventSink, ModelResponse, NullEventSink, Provider, SessionEvent, ToolCall, ToolOutcome,
    ToolRegistry, Usage,
    bootstrap,
    testing::project_state::ensure_state_tree,
    testing::provider::{ModelRequest, ProviderError},
    testing::session::turn_loop::SessionCapabilities,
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
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("lh-events-{}-{time}-{serial}", std::process::id()));
        fs::create_dir(&root).unwrap();
        ensure_state_tree(&root).unwrap();
        Self {
            root,
            id: SessionId::new("events").unwrap(),
        }
    }

    async fn runner(
        &self,
        provider: ScriptedProvider,
        events: Arc<dyn EventSink>,
    ) -> lh_core::SessionRunner {
        let mut tools = ToolRegistry::new();
        tools.register(Arc::new(BashTool::new(&self.root, self.id.as_str())));
        bootstrap::open_runner(
            &self.root,
            bootstrap::open_project_database(&self.root),
            &self.id,
            SessionCapabilities {
                provider: Arc::new(provider),
                reviewer: Arc::new(FailClosedReviewer),
                answerer: Arc::new(UnavailableAnswerer),
                tools,
                extensions: None,
                events,
                model: "stub/one".to_owned(),
                thinking: 0.0,
                configuration: lh_core::SharedConfiguration::new(lh_core::Configuration::default()),
                catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&std::env::temp_dir().join("lh-absent-catalog"))),
                apply_provider: None,
                apply_model: None,
            },
            TimestampMs(1),
        )
        .await
        .unwrap()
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
}

impl EventSink for RecordingSink {
    fn emit(&self, event: SessionEvent) {
        self.events.lock().unwrap().push(event);
    }
}

#[derive(Clone)]
struct ScriptedProvider {
    responses: Arc<Mutex<VecDeque<ModelResponse>>>,
    requests: Arc<Mutex<Vec<ModelRequest>>>,
}

impl ScriptedProvider {
    fn new(responses: Vec<ModelResponse>) -> Self {
        Self {
            responses: Arc::new(Mutex::new(responses.into())),
            requests: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn requests(&self) -> Vec<ModelRequest> {
        self.requests.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl Provider for ScriptedProvider {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        self.requests.lock().unwrap().push(request.clone());
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| ProviderError::new("script exhausted"))
    }
}

fn usage(output: u64) -> Usage {
    Usage {
        uncached_input: 10,
        cache_read: 0,
        cache_write: 0,
        output,
        reasoning: None,
    }
}

fn bash_call(command: &str) -> ToolCall {
    ToolCall {
        call_id: "call-1".to_owned(),
        tool_name: "bash".to_owned(),
        arguments: serde_json::json!({ "command": command }).to_string(),
    }
}

#[tokio::test]
async fn a_tool_turn_emits_the_live_event_sequence() {
    let fixture = Fixture::new();
    let provider = ScriptedProvider::new(vec![
        ModelResponse {
            text: None,
            tool_calls: vec![bash_call("ls")],
            usage: Some(usage(5)),
        },
        ModelResponse {
            text: Some("done".to_owned()),
            tool_calls: Vec::new(),
            usage: Some(usage(7)),
        },
    ]);
    let sink = RecordingSink::new();
    let runner = fixture.runner(provider, Arc::new(sink.clone())).await;
    runner.submit("list the files", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();

    let events = sink.events();
    assert!(matches!(events.first(), Some(SessionEvent::TurnStarted)));
    let request_completions: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            SessionEvent::RequestCompleted {
                kind: lh_core::RequestKind::Turn,
                usage,
                duration_ms,
            } => Some((*usage, *duration_ms)),
            _ => None,
        })
        .collect();
    assert_eq!(request_completions.len(), 2);
    assert_eq!(request_completions[0].0, Some(usage(5)));
    assert_eq!(request_completions[1].0, Some(usage(7)));

    let started = events.iter().find_map(|event| match event {
        SessionEvent::ToolCallStarted {
            tool_name,
            operation,
            ..
        } => Some((tool_name.clone(), operation.clone())),
        _ => None,
    });
    assert_eq!(started.as_ref().map(|(name, _)| name.as_str()), Some("bash"));
    assert!(started.unwrap().1.contains("ls"));

    let result = events.iter().find_map(|event| match event {
        SessionEvent::ToolResultStored {
            outcome,
            tool_name,
            ..
        } => Some((*outcome, tool_name.clone())),
        _ => None,
    });
    assert_eq!(result, Some((ToolOutcome::Completed, "bash".to_owned())));

    assert!(events.iter().any(|event| matches!(
        event,
        SessionEvent::AssistantMessage { text, .. } if text == "done"
    )));
    assert!(events
        .iter()
        .any(|event| matches!(event, SessionEvent::TurnBoundary { .. })));
}

#[tokio::test]
async fn a_null_sink_runs_a_turn_without_a_frontend() {
    let fixture = Fixture::new();
    let provider = ScriptedProvider::new(vec![ModelResponse {
        text: Some("ok".to_owned()),
        tool_calls: Vec::new(),
        usage: None,
    }]);
    let runner = fixture.runner(provider, Arc::new(NullEventSink)).await;
    runner.submit("hello", TimestampMs(10)).await.unwrap();
    let completed = runner.run_turns(&mut clock(20)).await.unwrap();
    assert_eq!(completed.len(), 1);
}

#[tokio::test]
async fn set_model_persists_and_applies_to_the_next_request() {
    let fixture = Fixture::new();
    let provider = ScriptedProvider::new(vec![
        ModelResponse {
            text: Some("first".to_owned()),
            tool_calls: Vec::new(),
            usage: None,
        },
        ModelResponse {
            text: Some("second".to_owned()),
            tool_calls: Vec::new(),
            usage: None,
        },
    ]);
    let runner = fixture
        .runner(provider.clone(), Arc::new(NullEventSink))
        .await;
    runner.submit("one", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    assert_eq!(provider.requests()[0].model, "stub/one");

    runner.set_model("stub/two", TimestampMs(30)).await.unwrap();
    assert_eq!(runner.metadata().await.unwrap().model.as_deref(), Some("stub/two"));

    runner.submit("two", TimestampMs(40)).await.unwrap();
    runner.run_turns(&mut clock(50)).await.unwrap();
    assert_eq!(provider.requests()[1].model, "stub/two");
}

#[tokio::test]
async fn the_runner_reads_history_and_metadata() {
    let fixture = Fixture::new();
    let provider = ScriptedProvider::new(vec![ModelResponse {
        text: Some("reply".to_owned()),
        tool_calls: Vec::new(),
        usage: None,
    }]);
    let runner = fixture.runner(provider, Arc::new(NullEventSink)).await;
    runner.submit("hello", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();

    let metadata = runner.metadata().await.unwrap();
    assert_eq!(metadata.id.as_str(), "events");
    assert!(metadata.title.is_some());

    let page = runner
        .history_page(None, std::num::NonZeroU16::new(50).unwrap())
        .await
        .unwrap();
    assert!(page.len() >= 3);
    let leaf = runner.active_leaf().await.unwrap();
    assert_eq!(leaf, Some(page.last().unwrap().ordinal));
    assert!(runner.session_grants().grants().await.unwrap().is_empty());
}