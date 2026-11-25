#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Mutex, atomic::{AtomicU64, Ordering}},
    time::{SystemTime, UNIX_EPOCH},
};

use lh_cli::app::state::{EngineMessage, TurnOutcome};
use lh_cli::engine::{ChannelEventSink, SessionBridge};
use lh_core::{
    FailClosedReviewer, ModelResponse, NullEventSink, Provider, SessionCapabilities, SessionId,
    ToolCall, ToolRegistry, UnavailableAnswerer, Usage, bootstrap,
    testing::provider::{ModelRequest, ProviderError},
};
use tokio::sync::mpsc;

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Workspace {
    root: PathBuf,
}

impl Workspace {
    fn new() -> Self {
        let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("lh-cli-flow-{}-{time}-{serial}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        lh_core::ensure_state_tree(&root).unwrap();
        Self { root }
    }

    fn capabilities(&self, _id: &str, provider: Arc<dyn Provider>, events: Arc<dyn lh_core::EventSink>) -> SessionCapabilities {
        let tools = ToolRegistry::new();
        SessionCapabilities {
            provider,
            reviewer: Arc::new(FailClosedReviewer),
            answerer: Arc::new(UnavailableAnswerer),
            asker: Arc::new(lh_core::UnavailableAsker),
            tools,
            extensions: None,
            events,
            model: "stub/model".to_owned(),
            thinking: 0.0,
            configuration: lh_core::SharedConfiguration::new(lh_core::Configuration::default()),
            catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&self.root.join("home"))),
            apply_provider: None,
            apply_model: None,
            provider_factory: None,
        }
    }
}

impl Workspace {
    /// The interrupt check runs a non-allowlisted command under an allow-all
    /// reviewer, so it needs a mode whose reviewer path runs allows silently.
    async fn allow_edits_configuration(&self) -> lh_core::SharedConfiguration {
        let home = self.root.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let mut writer = bootstrap::open_configuration_writer(
            bootstrap::open_project_database(&self.root),
            bootstrap::open_user_database(&home),
            Vec::new(),
        )
        .await
        .unwrap();
        writer
            .set("approval.mode", "allow_edits", lh_core::WriteScope::Project, lh_core::TimestampMs(1))
            .await
            .unwrap();
        lh_core::SharedConfiguration::new(writer.configuration().clone())
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[derive(Clone)]
struct ScriptedProvider {
    responses: Arc<Mutex<VecDeque<ModelResponse>>>,
}

#[async_trait::async_trait]
impl Provider for ScriptedProvider {
    async fn complete(&self, _request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        self.responses.lock().unwrap().pop_front().ok_or_else(|| ProviderError::new("script exhausted"))
    }
}

fn bash_call(command: &str) -> ToolCall {
    ToolCall {
        call_id: "c1".to_owned(),
        tool_name: "bash".to_owned(),
        arguments: serde_json::json!({"command": command}).to_string(),
    }
}

struct AllowReviewer;

#[async_trait::async_trait]
impl lh_core::Reviewer for AllowReviewer {
    async fn review(&self, _request: &lh_core::ReviewRequest<'_>) -> Result<lh_core::Verdict, lh_core::ReviewError> {
        Ok(lh_core::Verdict::allow("test allows"))
    }
}

async fn drain_turn(engine_rx: &mut mpsc::UnboundedReceiver<EngineMessage>) -> (Vec<lh_core::SessionEvent>, TurnOutcome) {
    let mut events = Vec::new();
    loop {
        match engine_rx.recv().await.unwrap() {
            EngineMessage::Session { event, .. } => events.push(event),
            EngineMessage::TurnFinished { outcome, .. } => return (events, outcome),
            _ => {}
        }
    }
}

#[tokio::test]
async fn a_session_runs_a_tool_turn_and_streams_events() {
    let workspace = Workspace::new();
    let id = SessionId::new("flow").unwrap();
    let provider = ScriptedProvider {
        responses: Arc::new(Mutex::new(VecDeque::from(vec![
            ModelResponse { text: None, tool_calls: vec![bash_call("ls")], usage: Some(Usage { output: 5, ..Usage::default() }), ..ModelResponse::default() },
            ModelResponse { text: Some("done".to_owned()), tool_calls: Vec::new(), usage: Some(Usage { output: 7, ..Usage::default() }), ..ModelResponse::default() },
        ]))),
    };
    let (engine_tx, mut engine_rx) = mpsc::unbounded_channel();
    let events = Arc::new(ChannelEventSink::new("flow", engine_tx.clone()));
    let bridge = SessionBridge::open(
        &workspace.root,
        bootstrap::open_project_database(&workspace.root),
        &id,
        workspace.capabilities("flow", Arc::new(provider), events),
        engine_tx,
    )
    .await
    .unwrap();

    bridge.submit("list the files").await.unwrap();
    let (events, outcome) = drain_turn(&mut engine_rx).await;
    assert!(matches!(outcome, TurnOutcome::Completed(1)));
    assert!(events.iter().any(|event| matches!(event, lh_core::SessionEvent::ToolCallStarted { .. })));
    assert!(events.iter().any(|event| matches!(event, lh_core::SessionEvent::ToolResultStored { .. })));
    assert!(events.iter().any(|event| matches!(event, lh_core::SessionEvent::AssistantMessage { text, .. } if text == "done")));
    bridge.close().await;
}

#[tokio::test]
async fn a_session_resumes_with_its_history() {
    let workspace = Workspace::new();
    let id = SessionId::new("resume").unwrap();
    let provider = ScriptedProvider {
        responses: Arc::new(Mutex::new(VecDeque::from(vec![ModelResponse {
            text: Some("first reply".to_owned()),
            tool_calls: Vec::new(),
            usage: None,
            ..ModelResponse::default()
        }]))),
    };
    let (engine_tx, mut engine_rx) = mpsc::unbounded_channel();
    let events = Arc::new(ChannelEventSink::new("resume", engine_tx.clone()));
    let bridge = SessionBridge::open(
        &workspace.root,
        bootstrap::open_project_database(&workspace.root),
        &id,
        workspace.capabilities("resume", Arc::new(provider), events),
        engine_tx.clone(),
    )
    .await
    .unwrap();
    bridge.submit("hello").await.unwrap();
    drain_turn(&mut engine_rx).await;
    bridge.close().await;
    drop(bridge);

    // Reopen the same session: history is durable.
    let provider = ScriptedProvider { responses: Arc::new(Mutex::new(VecDeque::new())) };
    let bridge = SessionBridge::open(
        &workspace.root,
        bootstrap::open_project_database(&workspace.root),
        &id,
        workspace.capabilities("resume", Arc::new(provider), Arc::new(NullEventSink)),
        engine_tx,
    )
    .await
    .unwrap();
    let page = bridge.runner().history_page(None, std::num::NonZeroU16::new(50).unwrap()).await.unwrap();
    assert!(page.iter().any(|entry| entry.kind == lh_core::EntryKind::AssistantMessage));
    assert_eq!(bridge.runner().metadata().await.unwrap().title.as_deref(), Some("hello"));
    bridge.close().await;
}

#[tokio::test]
async fn interrupt_stops_a_running_turn() {
    let workspace = Workspace::new();
    let id = SessionId::new("interrupt").unwrap();
    // A provider that never returns until interrupted would hang; instead use a
    // long-running bash command and interrupt it.
    let sleep_cmd = if cfg!(windows) {
        "Start-Sleep 30"
    } else {
        "sleep 30"
    };
    let provider = ScriptedProvider {
        responses: Arc::new(Mutex::new(VecDeque::from(vec![
            ModelResponse { text: None, tool_calls: vec![bash_call(sleep_cmd)], usage: None, ..ModelResponse::default() },
            ModelResponse { text: Some("after".to_owned()), tool_calls: Vec::new(), usage: None, ..ModelResponse::default() },
        ]))),
    };
    let (engine_tx, mut engine_rx) = mpsc::unbounded_channel();
    let events = Arc::new(ChannelEventSink::new("interrupt", engine_tx.clone()));
    let tools = ToolRegistry::new();
    let capabilities = SessionCapabilities {
        provider: Arc::new(provider),
        reviewer: Arc::new(AllowReviewer),
        answerer: Arc::new(UnavailableAnswerer),
        asker: Arc::new(lh_core::UnavailableAsker),
        tools,
        extensions: None,
        events,
        model: "stub/model".to_owned(),
        thinking: 0.0,
        configuration: workspace.allow_edits_configuration().await,
        catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&workspace.root.join("home"))),
        apply_provider: None,
        apply_model: None,
        provider_factory: None,
    };
    let bridge = SessionBridge::open(
        &workspace.root,
        bootstrap::open_project_database(&workspace.root),
        &id,
        capabilities,
        engine_tx,
    )
    .await
    .unwrap();
    bridge.submit("run a long command").await.unwrap();
    // Wait for the tool to start, then interrupt.
    loop {
        if let EngineMessage::Session { event: lh_core::SessionEvent::ToolCallStarted { .. }, .. } = engine_rx.recv().await.unwrap() {
            break;
        }
    }
    bridge.interrupt();
    let (_events, outcome) = drain_turn(&mut engine_rx).await;
    assert!(matches!(outcome, TurnOutcome::Interrupted));
    bridge.close().await;
}
struct TimedProvider;

#[async_trait::async_trait]
impl Provider for TimedProvider {
    async fn complete(&self, _request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        Ok(ModelResponse {
            text: Some("one".to_owned()),
            tool_calls: Vec::new(),
            usage: Some(Usage { output: 5, ..Usage::default() }),
            ..ModelResponse::default()
        })
    }
}

#[tokio::test]
async fn usage_totals_and_the_rate_survive_resume() {
    let workspace = Workspace::new();
    let id = SessionId::new("usage-flow").unwrap();
    let provider = TimedProvider;
    let (engine_tx, mut engine_rx) = mpsc::unbounded_channel();
    let events = Arc::new(ChannelEventSink::new("usage-flow", engine_tx.clone()));
    let bridge = SessionBridge::open(
        &workspace.root,
        bootstrap::open_project_database(&workspace.root),
        &id,
        workspace.capabilities("usage-flow", Arc::new(provider), events),
        engine_tx,
    )
    .await
    .unwrap();
    bridge.submit("hello").await.unwrap();
    let (_, outcome) = drain_turn(&mut engine_rx).await;
    assert!(matches!(outcome, TurnOutcome::Completed(1)));
    let totals = bridge.runner().usage_totals().await.unwrap();
    assert_eq!(totals.turn.requests, 1);
    assert_eq!(totals.turn.output, 5);
    assert!(totals.output_rate().is_some());
    let report = bridge.runner().context_report().await.unwrap();
    assert!(report.baseline.is_some());
    bridge.close().await;
    drop(bridge);

    let provider = TimedProvider;
    let (engine_tx, _engine_rx) = mpsc::unbounded_channel();
    let events = Arc::new(ChannelEventSink::new("usage-flow", engine_tx.clone()));
    let bridge = SessionBridge::open(
        &workspace.root,
        bootstrap::open_project_database(&workspace.root),
        &id,
        workspace.capabilities("usage-flow", Arc::new(provider), events),
        engine_tx,
    )
    .await
    .unwrap();
    let resumed = bridge.runner().usage_totals().await.unwrap();
    assert_eq!(resumed, totals);
    assert!(resumed.output_rate().is_some());
}

struct StreamingDeltaProvider;

#[async_trait::async_trait]
impl Provider for StreamingDeltaProvider {
    async fn complete(&self, _request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        Ok(ModelResponse {
            text: Some("fallback".to_owned()),
            ..ModelResponse::default()
        })
    }

    async fn complete_stream(
        &self,
        _request: &ModelRequest,
        events: mpsc::UnboundedSender<lh_core::ModelStreamEvent>,
        _cancel: Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<ModelResponse, ProviderError> {
        let _ = events.send(lh_core::ModelStreamEvent::ThinkingDelta("plan ".to_owned()));
        let _ = events.send(lh_core::ModelStreamEvent::ThinkingDelta("step".to_owned()));
        let _ = events.send(lh_core::ModelStreamEvent::TextDelta("hello ".to_owned()));
        let _ = events.send(lh_core::ModelStreamEvent::TextDelta("stream".to_owned()));
        let response = ModelResponse {
            text: Some("hello stream".to_owned()),
            ..ModelResponse::default()
        };
        Ok(response)
    }
}

#[tokio::test]
async fn live_streaming_deltas_flow_through_bridge_and_transcript() {
    let workspace = Workspace::new();
    let id = SessionId::new("stream-ui").unwrap();
    let (engine_tx, mut engine_rx) = mpsc::unbounded_channel();
    let events = Arc::new(ChannelEventSink::new("stream-ui", engine_tx.clone()));
    let bridge = SessionBridge::open(
        &workspace.root,
        bootstrap::open_project_database(&workspace.root),
        &id,
        workspace.capabilities("stream-ui", Arc::new(StreamingDeltaProvider), events),
        engine_tx,
    )
    .await
    .unwrap();
    bridge.submit("say hi").await.unwrap();
    let (events, outcome) = drain_turn(&mut engine_rx).await;
    assert!(matches!(outcome, TurnOutcome::Completed(1)));

    let mut transcript = lh_cli::transcript::Transcript::new(100);
    let mut saw_streaming_block = false;
    for event in events {
        match event {
            lh_core::SessionEvent::AssistantThinkingDelta { delta } => {
                transcript.assistant_thinking_delta(&delta);
                saw_streaming_block = matches!(
                    transcript.blocks().last(),
                    Some(lh_cli::transcript::Block::Streaming { .. })
                );
            }
            lh_core::SessionEvent::AssistantTextDelta { delta } => {
                transcript.assistant_text_delta(&delta);
                saw_streaming_block = matches!(
                    transcript.blocks().last(),
                    Some(lh_cli::transcript::Block::Streaming { .. })
                );
            }
            lh_core::SessionEvent::AssistantMessage { text, .. } => {
                transcript.commit_assistant_message(text);
            }
            _ => {}
        }
    }
    assert!(saw_streaming_block);
    assert_eq!(transcript.blocks().len(), 1);
    assert!(matches!(
        &transcript.blocks()[0],
        lh_cli::transcript::Block::Assistant { text } if text == "hello stream"
    ));
    bridge.close().await;
}
