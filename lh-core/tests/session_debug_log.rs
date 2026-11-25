#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::{
    Answer, AnswerError, Answerer, ApprovalPrompt, ConfigurationKey, NullEventSink, Provider,
    ToolCall, ToolRegistry, Usage, bootstrap,
    testing::{
        configuration::{ConfigurationWriter, WriteScope},
        entry_tree::EntryKind,
        project_state::{ensure_state_tree, session_output_directory},
        provider::{ModelRequest, ModelResponse, ProviderError},
        session::turn_loop::{SessionCapabilities, SessionRunner},
        session_debug_log::{
            CacheOutcome, DebugEvent, DebugEventKind, DebugLogMaxBytesKey, DebugLogMaxFilesKey,
            RotationBounds, SessionDebugLog, active_log_path, rotated_log_path,
        },
        store::{SessionId, TimestampMs},
        tools::{FailClosedReviewer, ReviewError, ReviewRequest, Reviewer, UnavailableAnswerer, Verdict},
    },
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    root: PathBuf,
    home: PathBuf,
    id: SessionId,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "lh-debug-log-{name}-{}-{time}-{serial}",
            std::process::id()
        ));
        let root = base.join("project");
        let home = base.join("home");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&home).unwrap();
        ensure_state_tree(&root).unwrap();
        Self {
            root,
            home,
            id: SessionId::new(format!("dbg-{name}")).unwrap(),
        }
    }

    fn output_dir(&self) -> PathBuf {
        session_output_directory(&self.root, self.id.as_str())
    }

    async fn open_writer(&self) -> ConfigurationWriter {
        bootstrap::open_configuration_writer(
            bootstrap::open_project_database(&self.root),
            bootstrap::open_user_database(&self.home),
            Vec::new(),
        )
        .await
        .unwrap()
    }

    async fn runner(
        &self,
        provider: Arc<dyn Provider>,
        reviewer: Arc<dyn Reviewer>,
        answerer: Arc<dyn Answerer>,
        configuration: lh_core::SharedConfiguration,
    ) -> SessionRunner {
        bootstrap::open_runner(
            &self.root,
            bootstrap::open_project_database(&self.root),
            &self.id,
            SessionCapabilities {
                provider,
                reviewer,
                answerer,
                asker: Arc::new(lh_core::UnavailableAsker),
                tools: ToolRegistry::new(),
                extensions: None,
                events: Arc::new(NullEventSink),
                model: "stub/one".to_owned(),
                thinking: 0.0,
                configuration,
                catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&self.home)),
                apply_provider: None,
                apply_model: None,
                provider_factory: None,
            },
            TimestampMs(1),
        )
        .await
        .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(base) = self.root.parent() {
            let _ = fs::remove_dir_all(base);
        }
    }
}

fn clock(start: i64) -> impl FnMut() -> TimestampMs {
    let mut next = start;
    move || {
        next += 10;
        TimestampMs(next)
    }
}

struct ScriptedProvider {
    steps: Mutex<VecDeque<Result<ModelResponse, ProviderError>>>,
}

impl ScriptedProvider {
    fn new(steps: Vec<Result<ModelResponse, ProviderError>>) -> Self {
        Self {
            steps: Mutex::new(steps.into()),
        }
    }
}

#[async_trait::async_trait]
impl Provider for ScriptedProvider {
    async fn complete(&self, _request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        self.steps
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| {
                Ok(ModelResponse {
                    text: Some("done".to_owned()),
                    tool_calls: Vec::new(),
                    usage: None,
                    ..Default::default()
                })
            })
    }
}

struct AskReviewer;

#[async_trait::async_trait]
impl Reviewer for AskReviewer {
    async fn review(&self, _request: &ReviewRequest<'_>) -> Result<Verdict, ReviewError> {
        Ok(Verdict::ask("confirm"))
    }
}

struct AllowOnceAnswerer;

#[async_trait::async_trait]
impl Answerer for AllowOnceAnswerer {
    async fn decide(&self, _prompt: &ApprovalPrompt<'_>) -> Result<Answer, AnswerError> {
        Ok(Answer::Once)
    }
}

fn read_events(path: &Path) -> Vec<DebugEvent> {
    let text = fs::read_to_string(path).unwrap();
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str::<DebugEvent>(line).unwrap())
        .collect()
}

#[tokio::test]
async fn turn_records_ordered_provider_dispatch_approval_and_result_events() {
    let fixture = Fixture::new("order");
    let writer = fixture.open_writer().await;
    let configuration = lh_core::SharedConfiguration::new(writer.configuration().clone());
    let provider = Arc::new(ScriptedProvider::new(vec![
        Ok(ModelResponse {
            text: None,
            tool_calls: vec![ToolCall {
                call_id: "c1".to_owned(),
                tool_name: "bash".to_owned(),
                arguments: r#"{"command":"echo ok"}"#.to_owned(),
            }],
            usage: Some(Usage {
                uncached_input: 100,
                cache_read: 50,
                cache_write: 10,
                output: 25,
                reasoning: None,
            }),
            ..Default::default()
        }),
        Ok(ModelResponse {
            text: Some("all finished".to_owned()),
            tool_calls: Vec::new(),
            usage: Some(Usage {
                uncached_input: 120,
                cache_read: 0,
                cache_write: 0,
                output: 12,
                reasoning: Some(3),
            }),
            ..Default::default()
        }),
    ]));
    let runner = fixture
        .runner(
            provider,
            Arc::new(AskReviewer),
            Arc::new(AllowOnceAnswerer),
            configuration,
        )
        .await;
    let mut now = clock(100);
    runner.submit("run echo", now()).await.unwrap();
    let turns = runner.run_turns(&mut now).await.unwrap();
    assert_eq!(turns.len(), 1);

    let events = read_events(&active_log_path(&fixture.output_dir()));
    let kinds: Vec<&str> = events
        .iter()
        .map(|event| match &event.kind {
            DebugEventKind::ProviderRequested { .. } => "provider_requested",
            DebugEventKind::ToolDispatched { .. } => "tool_dispatched",
            DebugEventKind::ApprovalDecided { .. } => "approval_decided",
            DebugEventKind::ToolCompleted { .. } => "tool_completed",
            DebugEventKind::ModeChanged { .. } => "mode_changed",
            DebugEventKind::SandboxLifecycle { .. } => "sandbox_lifecycle",
            DebugEventKind::ChildLifecycle { .. } => "child_lifecycle",
            DebugEventKind::TaskLifecycle { .. } => "task_lifecycle",
            DebugEventKind::Error { .. } => "error",
        })
        .collect();
    assert_eq!(
        kinds,
        vec![
            "provider_requested",
            "tool_dispatched",
            "provider_requested",
            "approval_decided",
            "tool_completed",
            "provider_requested",
        ]
    );
    assert!(events.iter().all(|event| event.session_id == fixture.id.as_str()));
    assert!(matches!(
        &events[0].kind,
        DebugEventKind::ProviderRequested {
            purpose,
            output_tokens: Some(25),
            cache_outcome: CacheOutcome::Hit,
            ..
        } if purpose == "turn"
    ));
    assert!(matches!(
        &events[2].kind,
        DebugEventKind::ProviderRequested { purpose, outcome, .. }
            if purpose == "reviewer" && outcome == "completed"
    ));
    assert!(matches!(
        &events[3].kind,
        DebugEventKind::ApprovalDecided {
            action_kind,
            outcome,
            grant_scope: Some(scope),
            ..
        } if action_kind == "command" && outcome == "allowed" && scope == "once"
    ));
    assert!(matches!(
        &events[4].kind,
        DebugEventKind::ToolCompleted {
            call_id,
            tool_name,
            outcome,
            exit_code: Some(0),
            ..
        } if call_id == "c1" && tool_name == "bash" && outcome == "completed"
    ));
    assert!(matches!(
        &events[5].kind,
        DebugEventKind::ProviderRequested {
            cache_outcome: CacheOutcome::Miss,
            reasoning_tokens: Some(3),
            ..
        }
    ));
}

#[tokio::test]
async fn secrets_prompt_bodies_and_response_text_never_appear_in_log() {
    let fixture = Fixture::new("redact");
    let writer = fixture.open_writer().await;
    let configuration = lh_core::SharedConfiguration::new(writer.configuration().clone());
    let provider = Arc::new(ScriptedProvider::new(vec![
        Ok(ModelResponse {
            text: Some("TOP_SECRET_MODEL_TEXT_1".to_owned()),
            tool_calls: vec![ToolCall {
                call_id: "c1".to_owned(),
                tool_name: "bash".to_owned(),
                arguments: r#"{"command":"echo sk-1234567890abcdef token=cmd_secret_99"}"#.to_owned(),
            }],
            usage: None,
            ..Default::default()
        }),
        Err(ProviderError::authentication(
            "stub",
            "rejected Authorization: Bearer tok_super_secret_value_12345",
        )),
    ]));
    let runner = fixture
        .runner(
            provider,
            Arc::new(AskReviewer),
            Arc::new(AllowOnceAnswerer),
            configuration,
        )
        .await;
    let mut now = clock(100);
    runner
        .submit("TOP_SECRET_USER_PROMPT_BODY", now())
        .await
        .unwrap();
    let result = runner.run_turns(&mut now).await;
    assert!(result.is_err());

    let raw = fs::read_to_string(active_log_path(&fixture.output_dir())).unwrap();
    for forbidden in [
        "TOP_SECRET_USER_PROMPT_BODY",
        "TOP_SECRET_MODEL_TEXT_1",
        "sk-1234567890abcdef",
        "cmd_secret_99",
        "tok_super_secret_value_12345",
    ] {
        assert!(
            !raw.contains(forbidden),
            "forbidden secret/body {forbidden:?} appeared in log: {raw}"
        );
    }
    assert!(raw.contains("[REDACTED]"));
}

#[tokio::test]
async fn rotation_keeps_bounded_file_set_and_respects_configuration_keys() {
    let fixture = Fixture::new("rotate");
    let mut writer = fixture.open_writer().await;
    writer
        .set(DebugLogMaxBytesKey::NAME, "240", WriteScope::Project, TimestampMs(1))
        .await
        .unwrap();
    writer
        .set(DebugLogMaxFilesKey::NAME, "2", WriteScope::Project, TimestampMs(2))
        .await
        .unwrap();
    let configuration = lh_core::SharedConfiguration::new(writer.configuration().clone());
    let log = SessionDebugLog::new(&fixture.root, fixture.id.as_str(), configuration.clone());

    for index in 0..15 {
        log.record(
            TimestampMs(100 + index),
            DebugEventKind::ModeChanged {
                from: "manual".to_owned(),
                to: "auto".to_owned(),
                source: format!("step-{index}"),
            },
        );
    }

    let dir = fixture.output_dir();
    assert!(active_log_path(&dir).exists());
    assert!(rotated_log_path(&dir, 1).exists());
    assert!(rotated_log_path(&dir, 2).exists());
    assert!(!rotated_log_path(&dir, 3).exists());

    for path in [
        active_log_path(&dir),
        rotated_log_path(&dir, 1),
        rotated_log_path(&dir, 2),
    ] {
        let events = read_events(&path);
        assert!(!events.is_empty());
    }

    writer
        .set(DebugLogMaxFilesKey::NAME, "1", WriteScope::Project, TimestampMs(3))
        .await
        .unwrap();
    configuration.replace(writer.configuration().clone());
    for index in 15..25 {
        log.record(
            TimestampMs(100 + index),
            DebugEventKind::ModeChanged {
                from: "auto".to_owned(),
                to: "yolo".to_owned(),
                source: format!("prune-{index}"),
            },
        );
    }
    assert!(active_log_path(&dir).exists());
    assert!(rotated_log_path(&dir, 1).exists());
    assert!(!rotated_log_path(&dir, 2).exists());
}

#[tokio::test]
async fn log_survives_resume_and_records_mode_changes_without_idle_worker() {
    let fixture = Fixture::new("resume");
    let mut writer = fixture.open_writer().await;
    let configuration = lh_core::SharedConfiguration::new(writer.configuration().clone());
    let mut now = clock(100);

    {
        let provider = Arc::new(ScriptedProvider::new(vec![Ok(ModelResponse {
            text: Some("first".to_owned()),
            tool_calls: Vec::new(),
            usage: None,
            ..Default::default()
        })]));
        let runner = fixture
            .runner(
                provider,
                Arc::new(FailClosedReviewer),
                Arc::new(UnavailableAnswerer),
                configuration.clone(),
            )
            .await;
        // Idle runner before any event creates no log file and spawns no worker.
        assert!(!active_log_path(&fixture.output_dir()).exists());

        runner.submit("hello", now()).await.unwrap();
        runner.run_turns(&mut now).await.unwrap();

        writer
            .set("approval.mode", "yolo", WriteScope::Project, now())
            .await
            .unwrap();
        configuration.replace(writer.configuration().clone());
        runner.observe_mode(now());
    }

    let first_count = read_events(&active_log_path(&fixture.output_dir())).len();
    assert_eq!(first_count, 2);

    {
        let provider = Arc::new(ScriptedProvider::new(vec![Ok(ModelResponse {
            text: Some("second".to_owned()),
            tool_calls: Vec::new(),
            usage: None,
            ..Default::default()
        })]));
        let runner = fixture
            .runner(
                provider,
                Arc::new(FailClosedReviewer),
                Arc::new(UnavailableAnswerer),
                configuration,
            )
            .await;
        runner.submit("again", now()).await.unwrap();
        runner.run_turns(&mut now).await.unwrap();
    }

    let events = read_events(&active_log_path(&fixture.output_dir()));
    assert_eq!(events.len(), 3);
    assert!(matches!(
        &events[1].kind,
        DebugEventKind::ModeChanged { from, to, .. } if from == "manual" && to == "yolo"
    ));
}

#[tokio::test]
async fn write_failure_never_fails_a_turn() {
    let fixture = Fixture::new("failure");
    // Place a regular file where the session output directory should be created,
    // forcing all log writes to fail with an I/O error.
    fs::write(fixture.output_dir(), b"not a directory").unwrap();

    let writer = fixture.open_writer().await;
    let configuration = lh_core::SharedConfiguration::new(writer.configuration().clone());
    let provider = Arc::new(ScriptedProvider::new(vec![Ok(ModelResponse {
        text: Some("turn still works".to_owned()),
        tool_calls: Vec::new(),
        usage: None,
        ..Default::default()
    })]));
    let runner = fixture
        .runner(
            provider,
            Arc::new(FailClosedReviewer),
            Arc::new(UnavailableAnswerer),
            configuration,
        )
        .await;
    let mut now = clock(100);
    runner.submit("hello", now()).await.unwrap();
    let turns = runner.run_turns(&mut now).await.unwrap();
    assert_eq!(turns.len(), 1);
    let page = runner
        .history_page(None, std::num::NonZeroU16::new(10).unwrap())
        .await
        .unwrap();
    assert!(page.iter().any(|entry| entry.kind == EntryKind::AssistantMessage));
}

#[tokio::test]
async fn records_side_request_background_task_and_child_lifecycle_events() {
    let fixture = Fixture::new("lifecycle");
    let mut writer = fixture.open_writer().await;
    writer
        .set("approval.mode", "yolo", WriteScope::Project, TimestampMs(1))
        .await
        .unwrap();
    let configuration = lh_core::SharedConfiguration::new(writer.configuration().clone());

    let provider = Arc::new(ScriptedProvider::new(vec![
        Ok(ModelResponse {
            text: Some("aside answer".to_owned()),
            tool_calls: Vec::new(),
            usage: Some(Usage {
                uncached_input: 20,
                cache_read: 0,
                cache_write: 0,
                output: 5,
                reasoning: None,
            }),
            ..Default::default()
        }),
        Ok(ModelResponse {
            text: None,
            tool_calls: vec![ToolCall {
                call_id: "bg1".to_owned(),
                tool_name: "bash".to_owned(),
                arguments: r#"{"command":"echo bg","disposition":"background"}"#.to_owned(),
            }],
            usage: None,
            ..Default::default()
        }),
        Ok(ModelResponse {
            text: Some("started background".to_owned()),
            tool_calls: Vec::new(),
            usage: None,
            ..Default::default()
        }),
    ]));
    let runner = fixture
        .runner(
            provider,
            Arc::new(FailClosedReviewer),
            Arc::new(UnavailableAnswerer),
            configuration,
        )
        .await;
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let mut now = clock(100);
    runner
        .side_request(
            "quick aside",
            tx,
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
            &mut now,
        )
        .await
        .unwrap();

    runner.submit("start bg", now()).await.unwrap();
    runner.run_turns(&mut now).await.unwrap();

    for _ in 0..80 {
        if runner.background_tasks().await.unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    let standalone_dir = fixture.root.join("standalone");
    let standalone = SessionDebugLog::for_directory(
        standalone_dir.clone(),
        "child-1",
        RotationBounds {
            max_bytes: 10_000,
            max_files: 1,
        },
    );
    standalone.record(
        TimestampMs(500),
        DebugEventKind::ChildLifecycle {
            child_id: "child-1".to_owned(),
            agent: "explore".to_owned(),
            disposition: "background".to_owned(),
            phase: "completed".to_owned(),
            model: Some("stub/child".to_owned()),
            external: false,
        },
    );
    assert!(active_log_path(&standalone_dir).exists());

    let events = read_events(&active_log_path(&fixture.output_dir()));
    assert!(events.iter().any(|event| matches!(
        &event.kind,
        DebugEventKind::ProviderRequested { purpose, .. } if purpose == "side"
    )));
    assert!(events.iter().any(|event| matches!(
        &event.kind,
        DebugEventKind::TaskLifecycle { task_id, phase, .. }
            if task_id.starts_with("bash-") && phase == "running"
    )));
    assert!(events.iter().any(|event| matches!(
        &event.kind,
        DebugEventKind::TaskLifecycle { task_id, phase, .. }
            if task_id.starts_with("bash-") && phase == "completed"
    )));
}
