#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Delegation checks: a foreground child completes with its report and usage,
//! a background child admits its completion to the parent, continuation reuses
//! the child, the concurrency cap queues in admission order, Ctrl+B detaches
//! without a restart, an interrupt admits nothing, dead records reconcile, a
//! read-only child cannot write, an oversized report spools, and a child's own
//! background task drives its next turn. Children run against a local stub
//! provider through the real auxiliary-model factory.

mod stub;

use std::{
    collections::VecDeque,
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use lh_core::{
    ChildDisposition, ChildSummary, SessionEvent, TaskState,
    bootstrap,
    testing::agents::{
        ChildRunRecord, ChildRuns, ChildSpawnError, ChildSpawnOutcome, ChildSpawnRequest,
        ChildSpawner,
    },
    testing::entry_tree::{EntryKind, EntryTree, entry_text},
    testing::project_state::{ensure_state_tree, sessions_directory},
    testing::provider::{
        AuthEntry, Credential, ModelReference, ProviderDeclaration, ProviderSet, Secret, Usage,
    },
    testing::session::{
        RequestUsages, Session,
        children::{ChildAssembly, ChildRegistry, ChildSlots},
        turn_loop::SessionCapabilities,
    },
    testing::store::{SessionId, TimestampMs},
    testing::tools::{FailClosedReviewer, ToolRegistry, UnavailableAnswerer},
};

use stub::{StubResponse, StubServer};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

fn now() -> TimestampMs {
    TimestampMs(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64,
    )
}

struct RecordingSink {
    events: Mutex<Vec<SessionEvent>>,
}

impl RecordingSink {
    fn new() -> Self {
        Self {
            events: Mutex::new(Vec::new()),
        }
    }

    fn snapshot(&self) -> Vec<SessionEvent> {
        self.events.lock().unwrap().clone()
    }
}

impl lh_core::EventSink for RecordingSink {
    fn emit(&self, event: SessionEvent) {
        self.events.lock().unwrap().push(event);
    }
}

struct Fixture {
    root: PathBuf,
    home: PathBuf,
    parent_id: SessionId,
    responses: Arc<Mutex<VecDeque<String>>>,
    server: StubServer,
    events: Arc<RecordingSink>,
}

impl Fixture {
    fn new() -> Self {
        let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let serial = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "lh-delegation-{}-{time}-{serial}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        ensure_state_tree(&root).unwrap();
        let home = root.join("home");
        fs::create_dir_all(&home).unwrap();
        let responses: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(VecDeque::new()));
        let queue = Arc::clone(&responses);
        let server = StubServer::start(move |request| {
            if request.path.ends_with("/models") {
                return StubResponse::json(r#"{"data":[{"id":"m1","context_length":8192},{"id":"m2","context_length":8192}]}"#);
            }
            let body = queue.lock().unwrap().pop_front();
            match body.as_deref() {
                Some("SLEEP") => {
                    std::thread::sleep(Duration::from_millis(400));
                    StubResponse::json(text_body("slept"))
                }
                Some(body) => StubResponse::json(body.to_owned()),
                None => StubResponse::json(text_body("ok")),
            }
        });
        Self {
            root,
            home,
            parent_id: SessionId::new("delegation").unwrap(),
            responses,
            server,
            events: Arc::new(RecordingSink::new()),
        }
    }

    fn push(&self, body: String) {
        self.responses.lock().unwrap().push_back(body);
    }

    async fn configuration(&self, writes: &[(&str, &str)]) -> lh_core::SharedConfiguration {
        let mut writer = bootstrap::open_configuration_writer(
            bootstrap::open_project_database(&self.root),
            bootstrap::open_user_database(&self.home),
            Vec::new(),
        )
        .await
        .unwrap();
        for (key, value) in writes {
            writer
                .set(key, value, lh_core::WriteScope::Project, TimestampMs(1))
                .await
                .unwrap();
        }
        lh_core::SharedConfiguration::new(writer.configuration().clone())
    }

    async fn factory(&self) -> lh_core::testing::provider::ProviderFactory {
        let declaration = ProviderDeclaration {
            id: "acme".to_owned(),
            base_url: self.server.base_url(),
            format: "chat-completions".to_owned(),
            catalog_url: Some(format!("{}/models", self.server.base_url())),
            catalog_reader: Some("openai-list".to_owned()),
            auth: AuthEntry::api_key(),
            extra_headers: Vec::new(),
            models: Vec::new(),
        };
        let (providers, errors) = ProviderSet::new(vec![declaration]);
        assert!(errors.is_empty());
        let credentials =
            bootstrap::open_credential_store(bootstrap::open_auth_database(&self.home));
        credentials
            .put(
                "acme",
                "api-key",
                &Credential::ApiKey {
                    api_key: Secret::new("sk-test"),
                },
                TimestampMs(1),
            )
            .await
            .unwrap();
        let user = bootstrap::open_user_database(&self.home);
        let empty = lh_core::testing::extensions::LoadedExtensions {
            extensions: Vec::new(),
            errors: Vec::new(),
        };
        let catalog = bootstrap::build_catalog_fetcher(&user, &empty);
        let login = bootstrap::build_openai_login(credentials.clone());
        bootstrap::build_provider_factory(providers, credentials, catalog, login)
    }

    async fn parent_database(&self) -> lh_core::testing::store::SessionDatabase {
        bootstrap::open_session(&sessions_directory(&self.root), &self.parent_id, TimestampMs(0))
            .await
            .unwrap()
    }

    async fn registry(&self, writes: &[(&str, &str)], slots: Arc<ChildSlots>) -> ChildRegistry {
        let database = self.parent_database().await;
        let configuration = self.configuration(writes).await;
        let assembly = ChildAssembly {
            workspace_root: self.root.clone(),
            parent_id: self.parent_id.clone(),
            parent_database: database.clone(),
            configuration: configuration.clone(),
            provider_factory: self.factory().await,
            catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&self.home)),
            reviewer: Arc::new(FailClosedReviewer),
            answerer: Arc::new(UnavailableAnswerer),
            project_grants: bootstrap::open_project_grants(bootstrap::open_project_database(
                &self.root,
            )),
            extensions: Vec::new(),
            events: Arc::clone(&self.events) as Arc<dyn lh_core::EventSink>,
            thinking: 0.0,
            parent_gate: Arc::new(lh_core::testing::tools::ApprovalGate::new(
                &self.root,
                &database,
                bootstrap::open_project_grants(bootstrap::open_project_database(&self.root)),
            )),
            opener: {
                let sessions = sessions_directory(&self.root);
                Arc::new(move |id, now| {
                    let sessions = sessions.clone();
                    Box::pin(async move {
                        bootstrap::open_session(&sessions, &id, now).await
                    })
                })
            },
            #[cfg(feature = "sandbox")]
            sandbox: Arc::new(lh_core::testing::sandbox::SessionSandbox::new(
                self.root.clone(),
                self.parent_id.as_str().to_owned(),
                lh_core::testing::project_state::sandbox_cache_directory(&self.home),
                configuration,
                Arc::new(NoGrants),
            )),
        };
        ChildRegistry::new(&database, assembly, slots)
    }

    fn request(&self, agent: &str, task: &str, background: bool) -> ChildSpawnRequest {
        ChildSpawnRequest {
            backend: "lh".to_owned(),
            agent: agent.to_owned(),
            task: task.to_owned(),
            label: task.to_owned(),
            model: Some(ModelReference::parse("acme/m1").unwrap()),
            background,
            notify_parent: true,
            child_id: None,
            call_entry: lh_core::testing::entry_tree::EntryOrdinal(0),
            now: now(),
        }
    }

    async fn child_entries(&self, child_id: &SessionId) -> Vec<lh_core::testing::entry_tree::MessageEntry> {
        let database =
            bootstrap::open_session(&sessions_directory(&self.root), child_id, TimestampMs(0))
                .await
                .unwrap();
        EntryTree::new(&database)
            .entries_after(None, 500.try_into().unwrap())
            .await
            .unwrap()
    }

    async fn wait_for<F>(&self, predicate: F) -> Vec<SessionEvent>
    where
        F: Fn(&[SessionEvent]) -> bool,
    {
        let deadline = SystemTime::now() + Duration::from_secs(15);
        loop {
            let events = self.events.snapshot();
            if predicate(&events) {
                return events;
            }
            assert!(SystemTime::now() < deadline, "timed out waiting for events: {events:?}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[cfg(feature = "sandbox")]
struct NoGrants;

#[cfg(feature = "sandbox")]
#[async_trait::async_trait]
impl lh_core::testing::sandbox::AccessGrants for NoGrants {
    async fn readable_paths(&self) -> Vec<PathBuf> {
        Vec::new()
    }
    async fn harness_write(&self) -> bool {
        false
    }
    async fn egress_hosts(&self) -> Vec<String> {
        Vec::new()
    }
}

fn text_body(text: &str) -> String {
    format!(
        r#"{{"choices":[{{"message":{{"content":{}}}}}],"usage":{{"prompt_tokens":100,"completion_tokens":20,"prompt_tokens_details":{{"cached_tokens":30}}}}}}"#,
        serde_json::to_string(text).unwrap()
    )
}

fn tool_body(call_id: &str, name: &str, arguments: &str) -> String {
    format!(
        r#"{{"choices":[{{"message":{{"content":null,"tool_calls":[{{"id":"{call_id}","type":"function","function":{{"name":"{name}","arguments":{}}}}}]}}}}],"usage":{{"prompt_tokens":50,"completion_tokens":10}}}}"#,
        serde_json::to_string(arguments).unwrap()
    )
}

fn completed(events: &[SessionEvent], child_id: &SessionId) -> Option<ChildSummary> {
    events.iter().find_map(|event| match event {
        SessionEvent::ChildCompleted { child, .. } if &child.child_id == child_id => {
            Some(child.clone())
        }
        _ => None,
    })
}

#[tokio::test]
async fn a_foreground_child_completes_with_its_report_and_usage() {
    let fixture = Fixture::new();
    fixture.push(text_body("found it: src/gate.rs:12"));
    let registry = fixture.registry(&[], Arc::new(ChildSlots::new())).await;
    let outcome = registry
        .spawn(fixture.request("explore", "locate the gate", false))
        .await
        .unwrap();
    let ChildSpawnOutcome::Completed(result) = outcome else {
        panic!("foreground spawn must complete: {outcome:?}");
    };
    assert_eq!(result.status, TaskState::Completed);
    assert_eq!(result.report, "found it: src/gate.rs:12");
    assert_eq!(result.summary.agent, "explore");
    assert_eq!(result.summary.disposition, ChildDisposition::Foreground);
    assert_eq!(
        result.usage,
        Some(Usage {
            uncached_input: 70,
            cache_read: 30,
            cache_write: 0,
            output: 20,
            reasoning: None,
        })
    );
    assert!(result.output_file.is_none());

    let child_id = result.summary.child_id.clone();
    let database = bootstrap::open_session(
        &sessions_directory(&fixture.root),
        &child_id,
        TimestampMs(0),
    )
    .await
    .unwrap();
    let metadata = Session::new(&database).metadata().await.unwrap();
    assert_eq!(metadata.parent.as_ref(), Some(&fixture.parent_id));
    assert!(metadata.title.unwrap().starts_with("explore:"));

    let parent = fixture.parent_database().await;
    let rows = RequestUsages::new(&parent).all().await.unwrap();
    assert!(rows
        .iter()
        .any(|row| row.kind == lh_core::RequestKind::Child && row.usage.is_some()));

    let listings = bootstrap::list_sessions(&fixture.root).await;
    assert!(listings.iter().all(|listing| listing.id != child_id));
    assert!(listings.iter().any(|listing| listing.id == fixture.parent_id));
}

#[tokio::test]
async fn a_background_child_admits_its_completion_to_the_parent() {
    let fixture = Fixture::new();
    fixture.push(text_body("background findings"));
    let registry = fixture.registry(&[], Arc::new(ChildSlots::new())).await;
    let outcome = registry
        .spawn(fixture.request("explore", "survey", true))
        .await
        .unwrap();
    let ChildSpawnOutcome::Running { summary, .. } = outcome else {
        panic!("background spawn must return running");
    };
    assert_eq!(summary.state, TaskState::Queued);
    let events = fixture
        .wait_for(|events| completed(events, &summary.child_id).is_some())
        .await;
    let child = completed(&events, &summary.child_id).unwrap();
    assert_eq!(child.state, TaskState::Completed);
    assert_eq!(child.disposition, ChildDisposition::Background);
    let notification = events.iter().find_map(|event| match event {
        SessionEvent::ChildCompleted { notification, .. } if !notification.is_empty() => {
            Some(notification.clone())
        }
        _ => None,
    });
    let notification = notification.expect("a natural background end admits a notification");
    assert!(notification.contains("[subagent explore completed: survey"));
    assert!(notification.contains("background findings"));

    let parent = fixture.parent_database().await;
    let pending = lh_core::testing::input_admission::InputAdmission::new(&parent)
        .pending_inputs_after(None, 10.try_into().unwrap())
        .await
        .unwrap();
    assert_eq!(pending.len(), 1);
}

#[tokio::test]
async fn a_continuation_reuses_the_child_and_a_running_child_rejects() {
    let fixture = Fixture::new();
    fixture.push(text_body("first report"));
    let registry = fixture.registry(&[], Arc::new(ChildSlots::new())).await;
    let ChildSpawnOutcome::Completed(first) = registry
        .spawn(fixture.request("explore", "first task", false))
        .await
        .unwrap()
    else {
        panic!("first spawn completes");
    };
    let child_id = first.summary.child_id.clone();

    fixture.push(text_body("second report"));
    let mut continuation = fixture.request("explore", "second task", false);
    continuation.child_id = Some(child_id.clone());
    let ChildSpawnOutcome::Completed(second) = registry.spawn(continuation).await.unwrap() else {
        panic!("continuation completes");
    };
    assert_eq!(second.summary.child_id, child_id);
    assert_eq!(second.report, "second report");
    let entries = fixture.child_entries(&child_id).await;
    let user_texts: Vec<String> = entries
        .iter()
        .filter(|entry| entry.kind == EntryKind::UserMessage)
        .map(|entry| entry_text(entry).unwrap())
        .collect();
    assert!(user_texts.iter().any(|text| text == "first task"));
    assert!(user_texts.iter().any(|text| text == "second task"));

    fixture.push("SLEEP".to_owned());
    let ChildSpawnOutcome::Running { summary: running, .. } = registry
        .spawn(fixture.request("explore", "long task", true))
        .await
        .unwrap()
    else {
        panic!("background spawn runs");
    };
    let mut rejected = fixture.request("explore", "too soon", false);
    rejected.child_id = Some(running.child_id.clone());
    let error = registry.spawn(rejected).await.unwrap_err();
    assert!(matches!(error, ChildSpawnError::Running { child_id } if child_id == running.child_id));

    let mut other_agent = fixture.request("general", "different agent", false);
    other_agent.child_id = Some(child_id.clone());
    fixture.push(text_body("new child"));
    let ChildSpawnOutcome::Completed(other) = registry.spawn(other_agent).await.unwrap() else {
        panic!("a different agent starts a new child");
    };
    assert_ne!(other.summary.child_id, child_id);
    assert_eq!(other.summary.agent, "general");
    fixture
        .wait_for(|events| completed(events, &running.child_id).is_some())
        .await;
}

#[tokio::test]
async fn the_concurrency_cap_queues_in_admission_order() {
    let fixture = Fixture::new();
    fixture.push("SLEEP".to_owned());
    fixture.push(text_body("second done"));
    let registry = fixture
        .registry(
            &[("subagents.max_concurrent", "1")],
            Arc::new(ChildSlots::new()),
        )
        .await;
    let ChildSpawnOutcome::Running { summary: first, .. } = registry
        .spawn(fixture.request("explore", "first", true))
        .await
        .unwrap()
    else {
        panic!("first runs");
    };
    let ChildSpawnOutcome::Running { summary: second, .. } = registry
        .spawn(fixture.request("explore", "second", true))
        .await
        .unwrap()
    else {
        panic!("second queues");
    };
    let parent = fixture.parent_database().await;
    let runs = ChildRuns::new(&parent);
    let deadline = SystemTime::now() + Duration::from_secs(5);
    loop {
        let first_record = runs.child(&first.child_id).await.unwrap().unwrap();
        let second_record = runs.child(&second.child_id).await.unwrap().unwrap();
        if first_record.state == TaskState::Running {
            assert_eq!(second_record.state, TaskState::Queued);
            break;
        }
        assert!(SystemTime::now() < deadline, "first child never started");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let events = fixture
        .wait_for(|events| {
            completed(events, &first.child_id).is_some()
                && completed(events, &second.child_id).is_some()
        })
        .await;
    let order: Vec<SessionId> = events
        .iter()
        .filter_map(|event| match event {
            SessionEvent::ChildCompleted { child, .. } => Some(child.child_id.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(order, vec![first.child_id, second.child_id]);
}

#[tokio::test]
async fn a_foreground_detach_moves_the_child_to_background() {
    let fixture = Fixture::new();
    fixture.push("SLEEP".to_owned());
    let registry = Arc::new(fixture.registry(&[], Arc::new(ChildSlots::new())).await);
    let request = fixture.request("explore", "detach me", false);
    let spawn = {
        let registry = Arc::clone(&registry);
        tokio::spawn(async move { registry.spawn(request).await })
    };
    let running_id = fixture
        .wait_for(|events| {
            events.iter().any(|event| {
                matches!(event, SessionEvent::ChildUpdated { child } if child.state == TaskState::Running)
            })
        })
        .await
        .iter()
        .find_map(|event| match event {
            SessionEvent::ChildUpdated { child } if child.state == TaskState::Running => {
                Some(child.child_id.clone())
            }
            _ => None,
        })
        .unwrap();
    assert!(registry.detach_foreground());
    let outcome = spawn.await.unwrap().unwrap();
    let ChildSpawnOutcome::Running { summary: detached, .. } = outcome else {
        panic!("detach must return running: {outcome:?}");
    };
    assert_eq!(detached.child_id, running_id);
    assert_eq!(detached.disposition, ChildDisposition::Background);
    let events = fixture
        .wait_for(|events| completed(events, &running_id).is_some())
        .await;
    assert_eq!(
        completed(&events, &running_id).unwrap().disposition,
        ChildDisposition::Background
    );
    let parent = fixture.parent_database().await;
    let pending = lh_core::testing::input_admission::InputAdmission::new(&parent)
        .pending_inputs_after(None, 10.try_into().unwrap())
        .await
        .unwrap();
    assert_eq!(pending.len(), 1);
}

#[tokio::test]
async fn an_interrupt_marks_children_interrupted_and_admits_nothing() {
    let fixture = Fixture::new();
    fixture.push("SLEEP".to_owned());
    let registry = fixture.registry(&[], Arc::new(ChildSlots::new())).await;
    let ChildSpawnOutcome::Running { summary, .. } = registry
        .spawn(fixture.request("explore", "interrupt me", true))
        .await
        .unwrap()
    else {
        panic!("background spawn runs");
    };
    fixture
        .wait_for(|events| {
            events.iter().any(|event| {
                matches!(event, SessionEvent::ChildUpdated { child } if child.child_id == summary.child_id && child.state == TaskState::Running)
            })
        })
        .await;
    registry.terminate_all(now()).await;
    let events = fixture
        .wait_for(|events| completed(events, &summary.child_id).is_some())
        .await;
    assert_eq!(
        completed(&events, &summary.child_id).unwrap().state,
        TaskState::Interrupted
    );
    let parent = fixture.parent_database().await;
    let pending = lh_core::testing::input_admission::InputAdmission::new(&parent)
        .pending_inputs_after(None, 10.try_into().unwrap())
        .await
        .unwrap();
    assert!(pending.is_empty());
}

#[tokio::test]
async fn dead_child_records_reconcile_when_the_parent_opens() {
    let fixture = Fixture::new();
    let parent = fixture.parent_database().await;
    let runs = ChildRuns::new(&parent);
    let dead = SessionId::new("c-dead").unwrap();
    runs.record(&ChildRunRecord {
        child_id: dead.clone(),
        backend: "lh".to_owned(),
        agent: "explore".to_owned(),
        label: "dead run".to_owned(),
        disposition: ChildDisposition::Background,
        state: TaskState::Running,
        model: "acme/m1".to_owned(),
        native_session_id: None,
        created_at: TimestampMs(1),
        started_at: Some(TimestampMs(1)),
        ended_at: None,
    })
    .await
    .unwrap();
    drop(parent);

    let runner = bootstrap::open_runner(
        &fixture.root,
        bootstrap::open_project_database(&fixture.root),
        &fixture.parent_id,
        SessionCapabilities {
            provider: Arc::new(StubParentProvider),
            reviewer: Arc::new(FailClosedReviewer),
            answerer: Arc::new(UnavailableAnswerer),
            asker: Arc::new(lh_core::UnavailableAsker),
            tools: ToolRegistry::new(),
            extensions: None,
            events: Arc::new(lh_core::NullEventSink),
            model: "stub".to_owned(),
            thinking: 0.0,
            configuration: fixture.configuration(&[]).await,
            catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&fixture.home)),
            apply_provider: None,
            apply_model: None,
            provider_factory: Some(fixture.factory().await),
        },
        TimestampMs(2),
    )
    .await
    .unwrap();
    assert!(runner.children().await.is_empty());
    let parent = fixture.parent_database().await;
    let record = ChildRuns::new(&parent).child(&dead).await.unwrap().unwrap();
    assert_eq!(record.state, TaskState::Interrupted);
    assert!(record.ended_at.is_some());
}

struct StubParentProvider;

#[async_trait::async_trait]
impl lh_core::testing::provider::Provider for StubParentProvider {
    async fn complete(
        &self,
        _request: &lh_core::testing::provider::ModelRequest,
    ) -> Result<lh_core::testing::provider::ModelResponse, lh_core::testing::provider::ProviderError>
    {
        Ok(lh_core::testing::provider::ModelResponse {
            text: Some("parent done".to_owned()),
            tool_calls: Vec::new(),
            usage: None,
            ..Default::default()
        })
    }
}

#[tokio::test]
async fn a_read_only_child_cannot_write() {
    let fixture = Fixture::new();
    fixture.push(tool_body(
        "call_1",
        "write",
        r#"{"path":"probe.txt","content":"x"}"#,
    ));
    fixture.push(tool_body("call_2", "bash", r#"{"command":"touch probe.txt"}"#));
    fixture.push(text_body("blocked, reporting instead"));
    let registry = fixture.registry(&[], Arc::new(ChildSlots::new())).await;
    let ChildSpawnOutcome::Completed(result) = registry
        .spawn(fixture.request("explore", "try a write", false))
        .await
        .unwrap()
    else {
        panic!("child completes");
    };
    assert_eq!(result.status, TaskState::Completed);
    assert_eq!(result.report, "blocked, reporting instead");
    let entries = fixture.child_entries(&result.summary.child_id).await;
    let results: Vec<lh_core::ToolResult> = entries
        .iter()
        .filter(|entry| entry.kind == EntryKind::ToolResult)
        .map(|entry| serde_json::from_str(&entry.payload).unwrap())
        .collect();
    assert_eq!(results.len(), 2);
    // The allowlist keeps `write` out of the child registry entirely.
    assert_eq!(
        results[0].execution_outcome,
        lh_core::testing::tools::ExecutionOutcome::Rejected
    );
    assert_eq!(results[0].bounded_output.as_deref(), Some("unknown tool write"));
    // The gate policy denies a mutating command before any review.
    assert_eq!(
        results[1].execution_outcome,
        lh_core::testing::tools::ExecutionOutcome::Rejected
    );
    assert!(results[1]
        .bounded_output
        .as_deref()
        .unwrap()
        .contains("read-only child policy allows only provably read-only workspace commands"));
    assert!(!fixture.root.join("probe.txt").exists());
}

#[tokio::test]
async fn an_oversized_report_spools_to_the_child_output_dir() {
    let fixture = Fixture::new();
    let long = "line\n".repeat(20_000);
    fixture.push(text_body(&long));
    let registry = fixture.registry(&[], Arc::new(ChildSlots::new())).await;
    let ChildSpawnOutcome::Completed(result) = registry
        .spawn(fixture.request("explore", "long report", false))
        .await
        .unwrap()
    else {
        panic!("child completes");
    };
    assert!(result.report.len() <= 50 * 1024);
    let output_file = result.output_file.expect("an oversized report spools");
    let path = fixture.root.join(&output_file.path);
    assert!(path.exists());
    assert_eq!(fs::read_to_string(&path).unwrap(), long);
}

#[cfg(not(feature = "sandbox"))]
#[tokio::test]
async fn a_childs_background_task_drives_its_next_turn() {
    let fixture = Fixture::new();
    fixture.push(tool_body(
        "call_1",
        "bash",
        r#"{"command":"ls","disposition":"background"}"#,
    ));
    fixture.push("SLEEP".to_owned());
    fixture.push(text_body("final report"));
    let registry = fixture.registry(&[], Arc::new(ChildSlots::new())).await;
    let ChildSpawnOutcome::Completed(result) = registry
        .spawn(fixture.request("explore", "wait for the task", false))
        .await
        .unwrap()
    else {
        panic!("child completes after its background task");
    };
    assert_eq!(result.status, TaskState::Completed);
    let entries = fixture.child_entries(&result.summary.child_id).await;
    let bash_result: lh_core::ToolResult = entries
        .iter()
        .find(|entry| entry.kind == EntryKind::ToolResult)
        .map(|entry| serde_json::from_str(&entry.payload).unwrap())
        .unwrap();
    assert_eq!(
        bash_result.execution_outcome,
        lh_core::testing::tools::ExecutionOutcome::Running
    );
    // The completion notification is child history, and a request after it
    // produced the next assistant message: the child drove its own next turn.
    let notification = entries
        .iter()
        .find(|entry| {
            entry.kind == EntryKind::UserMessage
                && entry_text(entry)
                    .map(|text| lh_core::is_task_notification(&text))
                    .unwrap_or(false)
        })
        .expect("the task completion is admitted to the child");
    assert!(entries.iter().any(|entry| {
        entry.kind == EntryKind::AssistantMessage && entry.ordinal > notification.ordinal
    }));
}

#[tokio::test]
async fn an_unknown_child_id_is_not_a_child_and_an_unknown_agent_fails() {
    let fixture = Fixture::new();
    let registry = fixture.registry(&[], Arc::new(ChildSlots::new())).await;
    let mut request = fixture.request("explore", "task", false);
    request.child_id = Some(SessionId::new("c-stranger").unwrap());
    let error = registry.spawn(request).await.unwrap_err();
    assert!(matches!(error, ChildSpawnError::NotAChild { .. }));
    let error = registry
        .spawn(fixture.request("nonexistent", "task", false))
        .await
        .unwrap_err();
    assert!(matches!(error, ChildSpawnError::Failed { .. }));
}
// ---- The subagent tool through the real engine and gate ----

struct AllowAllReviewer;

#[async_trait::async_trait]
impl lh_core::testing::tools::Reviewer for AllowAllReviewer {
    async fn review(
        &self,
        _request: &lh_core::testing::tools::ReviewRequest<'_>,
    ) -> Result<lh_core::testing::tools::Verdict, lh_core::testing::tools::ReviewError> {
        Ok(lh_core::testing::tools::Verdict::allow("test reviewer"))
    }
}

struct RecordingAnswerer {
    prompts: Mutex<Vec<String>>,
}

impl RecordingAnswerer {
    fn new() -> Self {
        Self {
            prompts: Mutex::new(Vec::new()),
        }
    }
}

#[async_trait::async_trait]
impl lh_core::testing::tools::Answerer for RecordingAnswerer {
    async fn decide(
        &self,
        prompt: &lh_core::testing::tools::ApprovalPrompt<'_>,
    ) -> Result<lh_core::testing::tools::Answer, lh_core::testing::tools::AnswerError> {
        self.prompts.lock().unwrap().push(prompt.action.kind().to_owned());
        Ok(lh_core::testing::tools::Answer::Once)
    }
}

enum ParentStep {
    Text(String),
    SubagentCall(String),
}

struct ParentProvider {
    steps: Arc<Mutex<VecDeque<ParentStep>>>,
    calls: AtomicU64,
}

#[async_trait::async_trait]
impl lh_core::testing::provider::Provider for ParentProvider {
    async fn complete(
        &self,
        _request: &lh_core::testing::provider::ModelRequest,
    ) -> Result<lh_core::testing::provider::ModelResponse, lh_core::testing::provider::ProviderError>
    {
        let step = self.steps.lock().unwrap().pop_front();
        let response = match step {
            Some(ParentStep::Text(text)) => lh_core::testing::provider::ModelResponse {
                text: Some(text),
                tool_calls: Vec::new(),
                usage: None,
                ..Default::default()
            },
            Some(ParentStep::SubagentCall(arguments)) => {
                let n = self.calls.fetch_add(1, Ordering::Relaxed);
                lh_core::testing::provider::ModelResponse {
                    text: None,
                    tool_calls: vec![lh_core::testing::provider::ToolCall {
                        call_id: format!("parent-call-{n}"),
                        tool_name: "subagent".to_owned(),
                        arguments,
                    }],
                    usage: None,
                    ..Default::default()
                }
            }
            None => lh_core::testing::provider::ModelResponse {
                text: Some("parent idle".to_owned()),
                tool_calls: Vec::new(),
                usage: None,
                ..Default::default()
            },
        };
        Ok(response)
    }
}

impl Fixture {
    async fn tool_runner(
        &self,
        steps: Vec<ParentStep>,
        writes: &[(&str, &str)],
        answerer: Arc<RecordingAnswerer>,
    ) -> lh_core::testing::session::turn_loop::SessionRunner {
        let declaration = ProviderDeclaration {
            id: "acme".to_owned(),
            base_url: self.server.base_url(),
            format: "chat-completions".to_owned(),
            catalog_url: Some(format!("{}/models", self.server.base_url())),
            catalog_reader: Some("openai-list".to_owned()),
            auth: AuthEntry::api_key(),
            extra_headers: Vec::new(),
            models: Vec::new(),
        };
        let user = bootstrap::open_user_database(&self.home);
        let empty = lh_core::testing::extensions::LoadedExtensions {
            extensions: Vec::new(),
            errors: Vec::new(),
        };
        let fetcher = bootstrap::build_catalog_fetcher(&user, &empty);
        fetcher
            .fetch(&declaration, Vec::new(), TimestampMs(1))
            .await
            .unwrap();
        let steps = Arc::new(Mutex::new(VecDeque::from(steps)));
        bootstrap::open_runner(
            &self.root,
            bootstrap::open_project_database(&self.root),
            &self.parent_id,
            SessionCapabilities {
                provider: Arc::new(ParentProvider {
                    steps: Arc::clone(&steps),
                    calls: AtomicU64::new(0),
                }),
                reviewer: Arc::new(AllowAllReviewer),
                answerer,
                asker: Arc::new(lh_core::UnavailableAsker),
                tools: ToolRegistry::new(),
                extensions: None,
                events: Arc::clone(&self.events) as Arc<dyn lh_core::EventSink>,
                model: "stub".to_owned(),
                thinking: 0.0,
                configuration: self.configuration(writes).await,
                catalog: bootstrap::open_catalog_store(&user),
                apply_provider: None,
                apply_model: None,
                provider_factory: Some(self.factory().await),
            },
            TimestampMs(1),
        )
        .await
        .unwrap()
    }

    async fn parent_entries(&self) -> Vec<lh_core::testing::entry_tree::MessageEntry> {
        let database = self.parent_database().await;
        EntryTree::new(&database)
            .entries_after(None, 500.try_into().unwrap())
            .await
            .unwrap()
    }

    fn subagent_results(entries: &[lh_core::testing::entry_tree::MessageEntry]) -> Vec<lh_core::ToolResult> {
        entries
            .iter()
            .filter(|entry| entry.kind == EntryKind::ToolResult)
            .filter_map(|entry| serde_json::from_str::<lh_core::ToolResult>(&entry.payload).ok())
            .filter(|result| result.tool_name == "subagent")
            .collect()
    }
}

fn subagent_arguments(value: serde_json::Value) -> String {
    serde_json::to_string(&value).unwrap()
}

#[tokio::test]
async fn the_subagent_tool_runs_a_foreground_child_and_returns_its_report() {
    let fixture = Fixture::new();
    fixture.push(text_body("child findings: src/gate.rs:12"));
    let answerer = Arc::new(RecordingAnswerer::new());
    let runner = fixture
        .tool_runner(
            vec![
                ParentStep::SubagentCall(subagent_arguments(serde_json::json!({
                    "agent": "explore", "task": "locate the gate", "description": "gate search"
                }))),
                ParentStep::Text("parent done".to_owned()),
            ],
            &[("subagents.default_model", "acme/m1")],
            Arc::clone(&answerer),
        )
        .await;
    runner.submit("delegate please", TimestampMs(1)).await.unwrap();
    let mut now = || now();
    runner.run_turns(&mut now).await.unwrap();
    let entries = fixture.parent_entries().await;
    let results = Fixture::subagent_results(&entries);
    assert_eq!(results.len(), 1);
    assert_eq!(
        results[0].execution_outcome,
        lh_core::testing::tools::ExecutionOutcome::Completed
    );
    assert!(results[0].bounded_output.as_deref().unwrap().contains("child findings"));
    let child = results[0].child.as_ref().expect("the result carries the child facts");
    assert_eq!(child.agent, "explore");
    assert_eq!(child.status, TaskState::Completed);
    assert_eq!(child.model, "acme/m1");
    assert!(child.usage.is_some());
    // The configured read-only model needs no spawn prompt.
    assert!(answerer.prompts.lock().unwrap().is_empty());
    assert!(entries.iter().any(|entry| {
        entry.kind == EntryKind::AssistantMessage
            && entry_text(entry).map(|text| text == "parent done").unwrap_or(false)
    }));
}

#[tokio::test]
async fn a_general_spawn_with_a_model_override_prompts_write_then_model() {
    let fixture = Fixture::new();
    fixture.push(text_body("implemented"));
    let answerer = Arc::new(RecordingAnswerer::new());
    let runner = fixture
        .tool_runner(
            vec![
                ParentStep::SubagentCall(subagent_arguments(serde_json::json!({
                    "agent": "general", "task": "implement it", "model": "acme/m2"
                }))),
                ParentStep::Text("parent done".to_owned()),
            ],
            &[
                ("subagents.default_model", "acme/m1"),
                ("subagents.general.enabled", "true"),
            ],
            Arc::clone(&answerer),
        )
        .await;
    runner.submit("delegate", TimestampMs(1)).await.unwrap();
    let mut now = || now();
    runner.run_turns(&mut now).await.unwrap();
    assert_eq!(
        *answerer.prompts.lock().unwrap(),
        vec!["subagent-write".to_owned(), "subagent-spawn".to_owned()]
    );
    let results = Fixture::subagent_results(&fixture.parent_entries().await);
    assert_eq!(results[0].child.as_ref().unwrap().model, "acme/m2");
    assert_eq!(results[0].child.as_ref().unwrap().status, TaskState::Completed);
}

#[tokio::test]
async fn a_disabled_agent_and_an_unconfigured_model_are_rejected() {
    let fixture = Fixture::new();
    let answerer = Arc::new(RecordingAnswerer::new());
    let runner = fixture
        .tool_runner(
            vec![
                ParentStep::SubagentCall(subagent_arguments(serde_json::json!({
                    "agent": "general", "task": "implement it"
                }))),
                ParentStep::SubagentCall(subagent_arguments(serde_json::json!({
                    "agent": "explore", "task": "look around"
                }))),
                ParentStep::Text("parent done".to_owned()),
            ],
            &[],
            Arc::clone(&answerer),
        )
        .await;
    runner.submit("delegate", TimestampMs(1)).await.unwrap();
    let mut now = || now();
    runner.run_turns(&mut now).await.unwrap();
    let results = Fixture::subagent_results(&fixture.parent_entries().await);
    assert_eq!(results.len(), 2);
    for result in &results {
        assert_eq!(
            result.execution_outcome,
            lh_core::testing::tools::ExecutionOutcome::Rejected
        );
        assert!(result.child.is_none());
    }
    assert!(results[0].bounded_output.as_deref().unwrap().contains("disabled"));
    assert!(results[1].bounded_output.as_deref().unwrap().contains("no model configured"));
    assert!(fixture.events.snapshot().iter().all(|event| !matches!(event, SessionEvent::ChildStarted { .. })));
}

#[tokio::test]
async fn a_background_tool_call_returns_running_and_the_completion_notifies() {
    let fixture = Fixture::new();
    fixture.push("SLEEP".to_owned());
    let answerer = Arc::new(RecordingAnswerer::new());
    let runner = fixture
        .tool_runner(
            vec![
                ParentStep::SubagentCall(subagent_arguments(serde_json::json!({
                    "agent": "explore", "task": "orthogonal work", "background": true
                }))),
                ParentStep::Text("parent continues".to_owned()),
            ],
            &[("subagents.default_model", "acme/m1")],
            Arc::clone(&answerer),
        )
        .await;
    runner.submit("delegate", TimestampMs(1)).await.unwrap();
    let mut now = || now();
    runner.run_turns(&mut now).await.unwrap();
    let results = Fixture::subagent_results(&fixture.parent_entries().await);
    assert_eq!(
        results[0].execution_outcome,
        lh_core::testing::tools::ExecutionOutcome::Running
    );
    let child = results[0].child.as_ref().unwrap();
    assert!(child.status.is_active());
    let child_id = child.child_id.clone();
    fixture
        .wait_for(|events| completed(events, &child_id).is_some())
        .await;
    assert!(runner.has_pending_input().await);
    runner.run_turns(&mut now).await.unwrap();
    let entries = fixture.parent_entries().await;
    assert!(entries.iter().any(|entry| {
        entry.kind == EntryKind::UserMessage
            && entry_text(entry)
                .map(|text| text.contains("[subagent explore completed"))
                .unwrap_or(false)
    }));
}

#[tokio::test]
async fn the_tool_continues_an_idle_child_by_id() {
    let fixture = Fixture::new();
    fixture.push(text_body("first report"));
    let answerer = Arc::new(RecordingAnswerer::new());
    let steps = Arc::new(Mutex::new(VecDeque::from(vec![
        ParentStep::SubagentCall(subagent_arguments(serde_json::json!({
            "agent": "explore", "task": "first task"
        }))),
        ParentStep::Text("first done".to_owned()),
    ])));
    let runner = {
        let declaration = ProviderDeclaration {
            id: "acme".to_owned(),
            base_url: fixture.server.base_url(),
            format: "chat-completions".to_owned(),
            catalog_url: Some(format!("{}/models", fixture.server.base_url())),
            catalog_reader: Some("openai-list".to_owned()),
            auth: AuthEntry::api_key(),
            extra_headers: Vec::new(),
            models: Vec::new(),
        };
        let user = bootstrap::open_user_database(&fixture.home);
        let empty = lh_core::testing::extensions::LoadedExtensions {
            extensions: Vec::new(),
            errors: Vec::new(),
        };
        bootstrap::build_catalog_fetcher(&user, &empty)
            .fetch(&declaration, Vec::new(), TimestampMs(1))
            .await
            .unwrap();
        bootstrap::open_runner(
            &fixture.root,
            bootstrap::open_project_database(&fixture.root),
            &fixture.parent_id,
            SessionCapabilities {
                provider: Arc::new(ParentProvider {
                    steps: Arc::clone(&steps),
                    calls: AtomicU64::new(0),
                }),
                reviewer: Arc::new(AllowAllReviewer),
                answerer,
                asker: Arc::new(lh_core::UnavailableAsker),
                tools: ToolRegistry::new(),
                extensions: None,
                events: Arc::clone(&fixture.events) as Arc<dyn lh_core::EventSink>,
                model: "stub".to_owned(),
                thinking: 0.0,
                configuration: fixture
                    .configuration(&[("subagents.default_model", "acme/m1")])
                    .await,
                catalog: bootstrap::open_catalog_store(&user),
                apply_provider: None,
                apply_model: None,
                provider_factory: Some(fixture.factory().await),
            },
            TimestampMs(1),
        )
        .await
        .unwrap()
    };
    runner.submit("delegate", TimestampMs(1)).await.unwrap();
    let mut now = || now();
    runner.run_turns(&mut now).await.unwrap();
    let first = Fixture::subagent_results(&fixture.parent_entries().await);
    let child_id = first[0].child.as_ref().unwrap().child_id.clone();

    fixture.push(text_body("second report"));
    {
        let mut queue = steps.lock().unwrap();
        queue.push_back(ParentStep::SubagentCall(subagent_arguments(serde_json::json!({
            "agent": "explore", "task": "second task", "child_id": child_id.as_str()
        }))));
        queue.push_back(ParentStep::Text("second done".to_owned()));
    }
    runner.submit("continue the child", TimestampMs(2)).await.unwrap();
    runner.run_turns(&mut now).await.unwrap();
    let results = Fixture::subagent_results(&fixture.parent_entries().await);
    assert_eq!(results.len(), 2);
    assert_eq!(
        results[1].child.as_ref().unwrap().child_id,
        child_id
    );
    assert!(results[1].bounded_output.as_deref().unwrap().contains("second report"));
    let entries = fixture.child_entries(&child_id).await;
    let tasks: Vec<String> = entries
        .iter()
        .filter(|entry| entry.kind == EntryKind::UserMessage)
        .filter_map(|entry| entry_text(entry).ok())
        .collect();
    assert!(tasks.iter().any(|text| text == "first task"));
    assert!(tasks.iter().any(|text| text == "second task"));
}
