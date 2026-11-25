#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::{
    EffectOutcome, EntryKind, ExecutionOutcome, FailClosedReviewer, ModelResponse, NullEventSink,
    Provider, QuestionAnswer, QuestionAsker, QuestionError, QuestionPrompt, SessionCapabilities,
    SessionId, TimestampMs, ToolCall, ToolRegistry, UnavailableAnswerer, UnavailableAsker, bootstrap,
    testing::{
        entry_tree::entry_text,
        provider::{ModelRequest, ProviderError},
        tools::payload_tool_result,
    },
};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Workspace {
    root: PathBuf,
}

impl Workspace {
    fn new() -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "lh-core-ask-{}-{time}-{serial}",
            std::process::id()
        ));
        std::fs::create_dir(&root).unwrap();
        lh_core::ensure_state_tree(&root).unwrap();
        Self { root }
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

struct ScriptedProvider {
    responses: Mutex<VecDeque<ModelResponse>>,
}

impl ScriptedProvider {
    fn new(responses: Vec<ModelResponse>) -> Self {
        Self {
            responses: Mutex::new(responses.into()),
        }
    }
}

#[async_trait::async_trait]
impl Provider for ScriptedProvider {
    async fn complete(&self, _request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| ProviderError::new("script exhausted"))
    }
}

struct FixedAsker {
    answer: Mutex<Option<Result<QuestionAnswer, QuestionError>>>,
    seen: Mutex<Vec<QuestionPrompt>>,
}

impl FixedAsker {
    fn answered(text: &str) -> Self {
        Self {
            answer: Mutex::new(Some(Ok(QuestionAnswer::Answered(text.to_owned())))),
            seen: Mutex::new(Vec::new()),
        }
    }
}

#[async_trait::async_trait]
impl QuestionAsker for FixedAsker {
    async fn ask(&self, prompt: &QuestionPrompt) -> Result<QuestionAnswer, QuestionError> {
        self.seen.lock().unwrap().push(prompt.clone());
        self.answer
            .lock()
            .unwrap()
            .take()
            .unwrap_or_else(|| Ok(QuestionAnswer::Cancelled))
    }
}

fn capabilities(
    workspace: &Workspace,
    provider: Arc<dyn Provider>,
    asker: Arc<dyn QuestionAsker>,
) -> SessionCapabilities {
    let home = workspace.root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    SessionCapabilities {
        provider,
        reviewer: Arc::new(FailClosedReviewer),
        answerer: Arc::new(UnavailableAnswerer),
        asker,
        tools: ToolRegistry::new(),
        extensions: None,
        events: Arc::new(NullEventSink),
        model: "stub/model".to_owned(),
        thinking: 0.0,
        configuration: lh_core::SharedConfiguration::new(lh_core::Configuration::default()),
        catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&home)),
        apply_provider: None,
        apply_model: None,
        provider_factory: None,
    }
}

fn ask_call(id: &str, args: serde_json::Value) -> ToolCall {
    ToolCall {
        call_id: id.to_owned(),
        tool_name: "ask".to_owned(),
        arguments: args.to_string(),
    }
}

#[tokio::test]
async fn ask_tool_forwards_prompt_and_returns_user_answer() {
    let workspace = Workspace::new();
    let asker = Arc::new(FixedAsker::answered("8080"));
    let provider = Arc::new(ScriptedProvider::new(vec![
        ModelResponse {
            text: None,
            tool_calls: vec![ask_call(
                "call-1",
                serde_json::json!({
                    "question": "Which port?",
                    "options": ["8080", "9090"],
                    "allow_freeform": false
                }),
            )],
            usage: None,
            ..Default::default()
        },
        ModelResponse {
            text: Some("Using 8080.".to_owned()),
            tool_calls: Vec::new(),
            usage: None,
            ..Default::default()
        },
    ]));
    let runner = bootstrap::open_runner(
        &workspace.root,
        bootstrap::open_project_database(&workspace.root),
        &SessionId::new("ask-ok").unwrap(),
        capabilities(&workspace, provider, asker.clone()),
        TimestampMs(1),
    )
    .await
    .unwrap();
    runner.submit("Pick port", TimestampMs(2)).await.unwrap();
    let mut clock = 10i64;
    let turns = runner
        .run_turns(&mut || {
            clock += 1;
            TimestampMs(clock)
        })
        .await
        .unwrap();
    assert_eq!(turns.len(), 1);
    let assistant_text = entry_text(&turns[0].assistant_entry).unwrap();
    assert_eq!(assistant_text, "Using 8080.");
    let seen = asker.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].question, "Which port?");
    assert!(!seen[0].allow_freeform);
    assert_eq!(seen[0].options.len(), 2);
}

#[tokio::test]
async fn unavailable_asker_returns_needs_input_rejection() {
    let workspace = Workspace::new();
    let provider = Arc::new(ScriptedProvider::new(vec![
        ModelResponse {
            text: None,
            tool_calls: vec![ask_call(
                "call-1",
                serde_json::json!({ "question": "Proceed with deploy?" }),
            )],
            usage: None,
            ..Default::default()
        },
        ModelResponse {
            text: Some("Waiting for answer.".to_owned()),
            tool_calls: Vec::new(),
            usage: None,
            ..Default::default()
        },
    ]));
    let runner = bootstrap::open_runner(
        &workspace.root,
        bootstrap::open_project_database(&workspace.root),
        &SessionId::new("ask-unavail").unwrap(),
        capabilities(&workspace, provider, Arc::new(UnavailableAsker)),
        TimestampMs(1),
    )
    .await
    .unwrap();
    runner.submit("Deploy", TimestampMs(2)).await.unwrap();
    let mut clock = 10i64;
    runner
        .run_turns(&mut || {
            clock += 1;
            TimestampMs(clock)
        })
        .await
        .unwrap();
    let entries = runner.active_branch_entries().await.unwrap();
    let tool_entry = entries
        .iter()
        .find(|entry| entry.kind == EntryKind::ToolResult)
        .expect("recorded tool result");
    let result = payload_tool_result(&tool_entry.payload).unwrap();
    assert_eq!(result.execution_outcome, ExecutionOutcome::Rejected);
    assert_eq!(result.effect_outcome, EffectOutcome::None);
    assert!(
        result
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("needs_input")
    );
}
