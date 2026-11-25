#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Workflow checks: pipeline per-item progression and the parallel barrier,
//! failure values reaching the script, schema retries and fail-closed, the
//! fan-out approval before the eleventh child, interrupt and replay resume,
//! a changed model re-running from the first mismatch, project trust, the
//! model-authored script approval, disabled-agent refusal and budget spend.
//! Children run against a prompt-keyed local stub through the real factory.

mod stub;

use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use lh_core::{
    SessionEvent, WorkflowOutcome, WorkflowRun, WorkflowRunState,
    bootstrap,
    testing::project_state::{ensure_state_tree, sessions_directory},
    testing::provider::{AuthEntry, ProviderDeclaration, ProviderSet},
    testing::session::children::{ChildAssembly, ChildRegistry, ChildSlots},
    testing::store::{SessionId, TimestampMs},
    testing::tools::{FailClosedReviewer, UnavailableAnswerer},
    testing::workflows::{WorkflowStore, discover, ensure_trusted, read_source},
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

fn text_body(text: &str) -> String {
    format!(
        r#"{{"choices":[{{"message":{{"content":{}}}}}],"usage":{{"prompt_tokens":100,"completion_tokens":20,"prompt_tokens_details":{{"cached_tokens":30}}}}}}"#,
        serde_json::to_string(text).unwrap()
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

struct TestAnswerer {
    prompts: Mutex<Vec<String>>,
    reject: Vec<String>,
    request_log: Arc<Mutex<Vec<String>>>,
    script_approved_before_children: AtomicBool,
}

impl TestAnswerer {
    fn new(request_log: Arc<Mutex<Vec<String>>>) -> Self {
        Self {
            prompts: Mutex::new(Vec::new()),
            reject: Vec::new(),
            request_log,
            script_approved_before_children: AtomicBool::new(false),
        }
    }

    fn rejecting(mut self, kind: &str) -> Self {
        self.reject.push(kind.to_owned());
        self
    }
}

#[async_trait::async_trait]
impl lh_core::testing::tools::Answerer for TestAnswerer {
    async fn decide(
        &self,
        prompt: &lh_core::testing::tools::ApprovalPrompt<'_>,
    ) -> Result<lh_core::testing::tools::Answer, lh_core::testing::tools::AnswerError> {
        let kind = prompt.action.kind().to_owned();
        if kind == "workflow-script" && self.request_log.lock().unwrap().is_empty() {
            self.script_approved_before_children
                .store(true, Ordering::SeqCst);
        }
        self.prompts.lock().unwrap().push(kind.clone());
        if self.reject.contains(&kind) {
            Ok(lh_core::testing::tools::Answer::Reject)
        } else {
            Ok(lh_core::testing::tools::Answer::Once)
        }
    }
}

#[derive(Clone)]
struct RunContext {
    root: PathBuf,
    home: PathBuf,
    parent_id: SessionId,
    markers: Arc<Mutex<Vec<(String, StubResponse)>>>,
    log: Arc<Mutex<Vec<String>>>,
    events: Arc<RecordingSink>,
    interrupt: Arc<AtomicBool>,
    server_url: String,
}

struct Fixture {
    context: RunContext,
    #[allow(dead_code)]
    server: StubServer,
}

impl Fixture {
    fn new() -> Self {
        let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let serial = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "lh-workflows-{}-{time}-{serial}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        ensure_state_tree(&root).unwrap();
        let home = root.join("home");
        fs::create_dir_all(&home).unwrap();
        let markers: Arc<Mutex<Vec<(String, StubResponse)>>> = Arc::new(Mutex::new(Vec::new()));
        let log: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let table = Arc::clone(&markers);
        let requests = Arc::clone(&log);
        let server = StubServer::start(move |request| {
            if request.path.ends_with("/models") {
                return StubResponse::json(
                    r#"{"data":[{"id":"m1","context_length":8192},{"id":"m2","context_length":8192}]}"#,
                );
            }
            let table = table.lock().unwrap();
            for (marker, response) in table.iter() {
                if request.body.contains(marker.as_str()) {
                    requests.lock().unwrap().push(marker.clone());
                    if let Some(text) = response.body.strip_prefix("SLEEP:") {
                        std::thread::sleep(Duration::from_millis(400));
                        return StubResponse::json(text_body(text));
                    }
                    return response.clone();
                }
            }
            requests.lock().unwrap().push("default".to_owned());
            StubResponse::json(text_body("ok"))
        });
        let context = RunContext {
            root,
            home,
            parent_id: SessionId::new("workflows").unwrap(),
            markers,
            log,
            events: Arc::new(RecordingSink::new()),
            interrupt: Arc::new(AtomicBool::new(false)),
            server_url: server.base_url(),
        };
        Self { context, server }
    }

    fn push(&self, marker: &str, text: &str) {
        self.context.push(marker, text);
    }

    fn push_sleep(&self, marker: &str, text: &str) {
        self.context.push_sleep(marker, text);
    }

    fn push_status(&self, marker: &str, status: u16, body: &str) {
        self.context.push_status(marker, status, body);
    }

    fn log_count(&self, marker: &str) -> usize {
        self.context.log_count(marker)
    }

    async fn children(
        &self,
        run_id: &lh_core::WorkflowRunId,
    ) -> Vec<lh_core::testing::workflows::WorkflowChildRecord> {
        self.context.children(run_id).await
    }

    async fn wait_for<F>(&self, predicate: F)
    where
        F: Fn(&[SessionEvent]) -> bool,
    {
        self.context.wait_for(predicate).await
    }
}

impl RunContext {
    fn push(&self, marker: &str, text: &str) {
        self.markers
            .lock()
            .unwrap()
            .push((marker.to_owned(), StubResponse::json(text_body(text))));
    }

    fn push_sleep(&self, marker: &str, text: &str) {
        self.markers.lock().unwrap().push((
            marker.to_owned(),
            StubResponse::json(format!("SLEEP:{text}")),
        ));
    }

    fn push_status(&self, marker: &str, status: u16, body: &str) {
        self.markers
            .lock()
            .unwrap()
            .push((marker.to_owned(), StubResponse::status(status, body)));
    }

    fn log_count(&self, marker: &str) -> usize {
        self.log
            .lock()
            .unwrap()
            .iter()
            .filter(|entry| *entry == marker)
            .count()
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

    fn declaration(&self) -> ProviderDeclaration {
        ProviderDeclaration {
            id: "acme".to_owned(),
            base_url: self.server_url.clone(),
            format: "chat-completions".to_owned(),
            catalog_url: Some(format!("{}/models", self.server_url)),
            catalog_reader: Some("openai-list".to_owned()),
            auth: AuthEntry::api_key(),
            extra_headers: Vec::new(),
            models: Vec::new(),
        }
    }

    async fn factory(&self) -> lh_core::testing::provider::ProviderFactory {
        let (providers, errors) = ProviderSet::new(vec![self.declaration()]);
        assert!(errors.is_empty());
        let credentials =
            bootstrap::open_credential_store(bootstrap::open_auth_database(&self.home));
        credentials
            .put(
                "acme",
                "api-key",
                &lh_core::testing::provider::Credential::ApiKey {
                    api_key: lh_core::testing::provider::Secret::new("sk-test"),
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

    async fn run_script(
        &self,
        script: &str,
        arguments: serde_json::Value,
        run_id: Option<lh_core::WorkflowRunId>,
        budget_tokens: Option<u64>,
        writes: &[(&str, &str)],
        answerer: Arc<TestAnswerer>,
    ) -> WorkflowOutcome {
        let configuration = self.configuration(writes).await;
        let factory = self.factory().await;
        let user = bootstrap::open_user_database(&self.home);
        let empty = lh_core::testing::extensions::LoadedExtensions {
            extensions: Vec::new(),
            errors: Vec::new(),
        };
        bootstrap::build_catalog_fetcher(&user, &empty)
            .fetch(&self.declaration(), Vec::new(), TimestampMs(1))
            .await
            .unwrap();
        let database = self.parent_database().await;
        let assembly = ChildAssembly {
            workspace_root: self.root.clone(),
            parent_id: self.parent_id.clone(),
            parent_database: database.clone(),
            configuration: configuration.clone(),
            provider_factory: factory.clone(),
            catalog: bootstrap::open_catalog_store(&user),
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
                    Box::pin(async move { bootstrap::open_session(&sessions, &id, now).await })
                })
            },
            #[cfg(feature = "sandbox")]
            sandbox: Arc::new(lh_core::testing::sandbox::SessionSandbox::new(
                self.root.clone(),
                self.parent_id.as_str().to_owned(),
                lh_core::testing::project_state::sandbox_cache_directory(&self.home),
                configuration.clone(),
                Arc::new(NoGrants),
            )),
        };
        let registry = ChildRegistry::new(&database, assembly, Arc::new(ChildSlots::new()));
        let call_entry = lh_core::testing::entry_tree::EntryTree::new(&database)
            .append(
                lh_core::testing::entry_tree::EntryKind::UserMessage,
                "\"workflow call\"",
                now(),
            )
            .await
            .unwrap()
            .ordinal;
        let gate = lh_core::testing::tools::ApprovalGate::new(
            &self.root,
            &database,
            bootstrap::open_project_grants(bootstrap::open_project_database(&self.root)),
        )
        .with_reviewer(Arc::new(AllowAllReviewer))
        .with_answerer(answerer)
        .with_configuration(configuration.clone());
        let approver = gate.approver();
        lh_core::testing::workflows::run(WorkflowRun {
            run_id,
            name: "test-run".to_owned(),
            origin: lh_core::testing::workflows::WorkflowOrigin::Model,
            script: script.to_owned(),
            arguments,
            backend: None,
            budget_tokens,
            approver,
            call_entry,
            spawner: Arc::new(registry),
            configuration,
            catalog: bootstrap::open_catalog_store(&user),
            providers: factory.providers().clone(),
            database,
            events: Arc::clone(&self.events) as Arc<dyn lh_core::EventSink>,
            interrupt: Arc::clone(&self.interrupt),
            now: now(),
        })
        .await
        .unwrap()
    }

    async fn children(
        &self,
        run_id: &lh_core::WorkflowRunId,
    ) -> Vec<lh_core::testing::workflows::WorkflowChildRecord> {
        WorkflowStore::new(&self.parent_database().await)
            .children(run_id)
            .await
            .unwrap()
    }

    async fn wait_for<F>(&self, predicate: F)
    where
        F: Fn(&[SessionEvent]) -> bool,
    {
        let deadline = SystemTime::now() + Duration::from_secs(15);
        loop {
            if predicate(&self.events.snapshot()) {
                return;
            }
            assert!(SystemTime::now() < deadline, "timed out waiting for events");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.context.root);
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

const DEFAULT_MODEL: &[(&str, &str)] = &[("workflows.default_model", "acme/m1")];

#[tokio::test]
async fn a_pipeline_advances_per_item_and_parallel_waits_for_all() {
    let fixture = Fixture::new();
    fixture.push("stage1 a", "A1");
    fixture.push("stage1 b", "B1");
    fixture.push("stage2 A1", "A2");
    fixture.push("stage2 B1", "B2");
    fixture.push("merge1", "M1");
    fixture.push("merge2", "M2");
    let script = r#"
local results = pipeline({"a", "b"}, {
  function(item, original, index) return agent({prompt = "stage1 " .. item, label = "s1"}) end,
  function(prev, original, index) return agent({prompt = "stage2 " .. prev, label = "s2"}) end,
})
local merged = parallel({
  function() return agent({prompt = "merge1"}) end,
  function() return agent({prompt = "merge2"}) end,
})
return {pipeline = results, parallel = merged}
"#;
    let answerer = Arc::new(TestAnswerer::new(Arc::clone(&fixture.context.log)));
    let outcome = fixture.context
        .run_script(script, serde_json::json!({}), None, None, DEFAULT_MODEL, answerer)
        .await;
    assert_eq!(outcome.state, WorkflowRunState::Completed);
    let result = outcome.result.unwrap();
    for expected in ["A2", "B2", "M1", "M2"] {
        assert!(result.contains(expected), "result missing {expected}: {result}");
    }
    let children = fixture.children(&outcome.run_id).await;
    assert_eq!(children.len(), 6);
    // Both first stages start before any second stage: no inter-stage barrier.
    assert_eq!(children[0].label, "s1");
    assert_eq!(children[1].label, "s1");
    assert!(children[2..].iter().all(|child| child.label != "s1"));
    for marker in ["stage1 a", "stage1 b", "stage2 A1", "stage2 B1", "merge1", "merge2"] {
        assert_eq!(fixture.log_count(marker), 1, "{marker} ran once");
    }
}

#[tokio::test]
async fn a_failed_child_returns_a_failure_value_the_script_handles() {
    let fixture = Fixture::new();
    fixture.push_status("fail child", 500, r#"{"error":"boom"}"#);
    let script = r#"
local result = agent({prompt = "fail child"})
if result.failure then
  return "handled:" .. result.status
end
return "unexpected:" .. tostring(result)
"#;
    let answerer = Arc::new(TestAnswerer::new(Arc::clone(&fixture.context.log)));
    let outcome = fixture.context
        .run_script(script, serde_json::json!({}), None, None, DEFAULT_MODEL, answerer)
        .await;
    assert_eq!(outcome.state, WorkflowRunState::Completed);
    assert_eq!(outcome.result.unwrap(), "handled:failed");
}

#[tokio::test]
async fn a_schema_child_retries_until_valid() {
    let fixture = Fixture::new();
    fixture.push("corrected JSON", r#"{"n":3}"#);
    fixture.push("schema child", "here is the answer in prose");
    let script = r#"
return agent({prompt = "schema child", schema = {type = "object", properties = {n = {type = "integer"}}, required = {"n"}}})
"#;
    let answerer = Arc::new(TestAnswerer::new(Arc::clone(&fixture.context.log)));
    let outcome = fixture.context
        .run_script(script, serde_json::json!({}), None, None, DEFAULT_MODEL, answerer)
        .await;
    assert_eq!(outcome.state, WorkflowRunState::Completed);
    let result = outcome.result.unwrap();
    assert!(result.contains("\"n\":3"), "result: {result}");
    assert_eq!(fixture.log_count("schema child"), 1);
    assert_eq!(fixture.log_count("corrected JSON"), 1);
}

#[tokio::test]
async fn a_schema_child_fails_closed_after_bounded_retries() {
    let fixture = Fixture::new();
    fixture.push("corrected JSON", "still prose");
    fixture.push("bad schema", "prose answer");
    let script = r#"
local result = agent({prompt = "bad schema", schema = {type = "object", required = {"n"}}})
if result.failure then return "schema-failed:" .. result.status end
return "unexpected"
"#;
    let answerer = Arc::new(TestAnswerer::new(Arc::clone(&fixture.context.log)));
    let outcome = fixture.context
        .run_script(script, serde_json::json!({}), None, None, DEFAULT_MODEL, answerer)
        .await;
    assert_eq!(outcome.state, WorkflowRunState::Completed);
    assert_eq!(outcome.result.unwrap(), "schema-failed:failed");
    assert_eq!(fixture.log_count("bad schema"), 1);
    assert_eq!(fixture.log_count("corrected JSON"), 5);
}

#[tokio::test]
async fn the_fanout_approval_asks_once_before_the_eleventh_child() {
    let fixture = Fixture::new();
    for index in 1..=12 {
        fixture.push(&format!("fan {index}"), &format!("R{index}"));
    }
    let script = r#"
local reports = {}
for index = 1, 12 do
  reports[index] = agent({prompt = "fan " .. index})
end
return tostring(#reports)
"#;
    let answerer = Arc::new(TestAnswerer::new(Arc::clone(&fixture.context.log)));
    let outcome = fixture.context
        .run_script(script, serde_json::json!({}), None, None, DEFAULT_MODEL, Arc::clone(&answerer))
        .await;
    assert_eq!(outcome.state, WorkflowRunState::Completed);
    assert_eq!(outcome.result.unwrap(), "12");
    assert_eq!(
        *answerer.prompts.lock().unwrap(),
        vec!["workflow-fanout".to_owned()]
    );
    assert_eq!(fixture.children(&outcome.run_id).await.len(), 12);
}

#[tokio::test]
async fn a_fanout_denial_stops_the_run() {
    let fixture = Fixture::new();
    for index in 1..=12 {
        fixture.push(&format!("fan {index}"), &format!("R{index}"));
    }
    let script = r#"
for index = 1, 12 do
  agent({prompt = "fan " .. index})
end
return "done"
"#;
    let answerer = Arc::new(
        TestAnswerer::new(Arc::clone(&fixture.context.log)).rejecting("workflow-fanout"),
    );
    let outcome = fixture.context
        .run_script(script, serde_json::json!({}), None, None, DEFAULT_MODEL, answerer)
        .await;
    assert_eq!(outcome.state, WorkflowRunState::Failed);
    assert!(outcome.result.unwrap().contains("fan-out denied"));
    assert_eq!(fixture.children(&outcome.run_id).await.len(), 10);
}

#[tokio::test]
async fn an_interrupted_run_resumes_from_stored_children() {
    let fixture = Fixture::new();
    fixture.push("resume a", "RA");
    fixture.push_sleep("resume b", "RB");
    let script = r#"
local a = agent({prompt = "resume a"})
local b = agent({prompt = "resume b"})
return a .. "|" .. b
"#;
    let answerer = Arc::new(TestAnswerer::new(Arc::clone(&fixture.context.log)));
    let context = fixture.context.clone();
    let run = tokio::spawn(async move {
        context
            .run_script(script, serde_json::json!({}), None, None, DEFAULT_MODEL, answerer)
            .await
    });
    fixture
        .wait_for(|events| {
            events.iter().any(|event| {
                matches!(event, SessionEvent::ChildCompleted { child, .. } if child.label == "resume a")
            })
        })
        .await;
    fixture.context.interrupt.store(true, Ordering::Relaxed);
    let outcome = run.await.unwrap();
    assert_eq!(outcome.state, WorkflowRunState::Interrupted);
    let first_children = fixture.children(&outcome.run_id).await;
    assert_eq!(first_children.len(), 2);
    assert_eq!(first_children[0].report.as_deref(), Some("RA"));
    assert!(first_children[1].report.is_none());

    fixture.context.interrupt.store(false, Ordering::Relaxed);
    fixture.context.markers.lock().unwrap().clear();
    fixture.push("resume b", "RB");
    let answerer = Arc::new(TestAnswerer::new(Arc::clone(&fixture.context.log)));
    let resumed = fixture.context
        .run_script(
            "",
            serde_json::json!({}),
            Some(outcome.run_id.clone()),
            None,
            DEFAULT_MODEL,
            answerer,
        )
        .await;
    assert_eq!(resumed.state, WorkflowRunState::Completed);
    assert_eq!(resumed.result.unwrap(), "RA|RB");
    assert_eq!(fixture.log_count("resume a"), 1);
    let children = fixture.children(&resumed.run_id).await;
    assert_eq!(children.len(), 2);
    assert_eq!(children[0].child_session_id, first_children[0].child_session_id);
    assert_ne!(children[1].child_session_id, first_children[1].child_session_id);
    assert_eq!(children[1].report.as_deref(), Some("RB"));
}

#[tokio::test]
async fn a_changed_model_reruns_from_the_first_mismatch() {
    let fixture = Fixture::new();
    fixture.push("model a", "A");
    fixture.push("model b", "B");
    let script = r#"
local a = agent({prompt = "model a"})
local b = agent({prompt = "model b"})
return a .. b
"#;
    let answerer = Arc::new(TestAnswerer::new(Arc::clone(&fixture.context.log)));
    let first = fixture.context
        .run_script(script, serde_json::json!({}), None, None, DEFAULT_MODEL, answerer)
        .await;
    assert_eq!(first.state, WorkflowRunState::Completed);
    let first_children = fixture.children(&first.run_id).await;

    let answerer = Arc::new(TestAnswerer::new(Arc::clone(&fixture.context.log)));
    let resumed = fixture.context
        .run_script(
            "",
            serde_json::json!({}),
            Some(first.run_id.clone()),
            None,
            &[("workflows.default_model", "acme/m2")],
            answerer,
        )
        .await;
    assert_eq!(resumed.state, WorkflowRunState::Completed);
    assert_eq!(resumed.result.unwrap(), "AB");
    assert_eq!(fixture.log_count("model a"), 2);
    assert_eq!(fixture.log_count("model b"), 2);
    let children = fixture.children(&resumed.run_id).await;
    assert_eq!(children.len(), 2);
    assert_ne!(children[0].child_session_id, first_children[0].child_session_id);
    assert_ne!(children[1].child_session_id, first_children[1].child_session_id);
}

#[tokio::test]
async fn a_disabled_agent_cannot_be_enabled_by_a_script() {
    let fixture = Fixture::new();
    let script = r#"return agent({prompt = "write something", agent = "general"})"#;
    let answerer = Arc::new(TestAnswerer::new(Arc::clone(&fixture.context.log)));
    let outcome = fixture.context
        .run_script(script, serde_json::json!({}), None, None, DEFAULT_MODEL, answerer)
        .await;
    assert_eq!(outcome.state, WorkflowRunState::Failed);
    assert!(outcome.result.unwrap().contains("disabled"));
    assert!(fixture.children(&outcome.run_id).await.is_empty());
}

#[tokio::test]
async fn child_spend_reconciles_against_the_run_budget() {
    let fixture = Fixture::new();
    fixture.push("budget child", "counted");
    let script = r#"
agent({prompt = "budget child"})
local current = budget()
return {spent = current.spent, remaining = current.remaining, total = current.total}
"#;
    let answerer = Arc::new(TestAnswerer::new(Arc::clone(&fixture.context.log)));
    let outcome = fixture.context
        .run_script(
            script,
            serde_json::json!({}),
            None,
            Some(1000),
            DEFAULT_MODEL,
            answerer,
        )
        .await;
    assert_eq!(outcome.state, WorkflowRunState::Completed);
    let result = outcome.result.unwrap();
    assert!(result.contains("\"spent\":120"), "result: {result}");
    assert!(result.contains("\"remaining\":880"), "result: {result}");
    assert!(result.contains("\"total\":1000"), "result: {result}");
    let parent = fixture.context.parent_database().await;
    let rows = lh_core::testing::session::RequestUsages::new(&parent)
        .all()
        .await
        .unwrap();
    assert!(rows
        .iter()
        .any(|row| row.kind == lh_core::RequestKind::Child && row.usage.is_some()));
}

#[tokio::test]
async fn project_workflows_require_trust_and_a_fresh_clone_prompts_again() {
    let fixture = Fixture::new();
    let project_directory = fixture.context.root.join(".agents").join("workflows");
    fs::create_dir_all(&project_directory).unwrap();
    fs::write(project_directory.join("demo.lua"), "return 1").unwrap();
    let user_directory = fixture.context.home.join(".local/share/lh/workflows");
    fs::create_dir_all(&user_directory).unwrap();
    fs::write(user_directory.join("personal.lua"), "return 2").unwrap();
    fs::write(user_directory.join("demo.lua"), "return 3").unwrap();

    let files = discover(&fixture.context.home, &fixture.context.root);
    let demo = files.iter().find(|file| file.name == "demo").unwrap();
    assert_eq!(demo.origin, lh_core::testing::workflows::WorkflowOrigin::User);
    assert!(files
        .iter()
        .any(|file| file.name == "personal"
            && file.origin == lh_core::testing::workflows::WorkflowOrigin::User));
    let project_demo = lh_core::testing::workflows::WorkflowFile {
        name: "demo".to_owned(),
        path: project_directory.join("demo.lua"),
        origin: lh_core::testing::workflows::WorkflowOrigin::Project,
    };
    let source = read_source(&project_demo).unwrap();

    struct CountingDecider {
        calls: AtomicUsize,
        approve: bool,
    }
    #[async_trait::async_trait]
    impl lh_core::testing::extensions::TrustDecider for CountingDecider {
        async fn decide(&self, _name: &str, _summary: &str) -> bool {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.approve
        }
    }

    let store = bootstrap::open_trust_store(bootstrap::open_project_database(&fixture.context.root));
    let decider = CountingDecider {
        calls: AtomicUsize::new(0),
        approve: true,
    };
    assert!(ensure_trusted(&store, &decider, "demo", &source, now()).await.unwrap());
    assert_eq!(decider.calls.load(Ordering::SeqCst), 1);
    assert!(ensure_trusted(&store, &decider, "demo", &source, now()).await.unwrap());
    assert_eq!(decider.calls.load(Ordering::SeqCst), 1);
    assert!(ensure_trusted(&store, &decider, "demo", "return 99", now()).await.unwrap());
    assert_eq!(decider.calls.load(Ordering::SeqCst), 2);

    let refusing = CountingDecider {
        calls: AtomicUsize::new(0),
        approve: false,
    };
    assert!(!ensure_trusted(&store, &refusing, "other", "return 1", now()).await.unwrap());
    assert!(!ensure_trusted(&store, &refusing, "other", "return 1", now()).await.unwrap());
    assert_eq!(refusing.calls.load(Ordering::SeqCst), 2);

    let fresh_root = std::env::temp_dir().join(format!("lh-wf-fresh-{}", std::process::id()));
    fs::create_dir(&fresh_root).unwrap();
    ensure_state_tree(&fresh_root).unwrap();
    let fresh_store = bootstrap::open_trust_store(bootstrap::open_project_database(&fresh_root));
    assert!(ensure_trusted(&fresh_store, &decider, "demo", &source, now()).await.unwrap());
    assert_eq!(decider.calls.load(Ordering::SeqCst), 3);
    let _ = fs::remove_dir_all(&fresh_root);
}

struct WorkflowCallProvider {
    script: String,
    calls: AtomicU64,
}

#[async_trait::async_trait]
impl lh_core::testing::provider::Provider for WorkflowCallProvider {
    async fn complete(
        &self,
        _request: &lh_core::testing::provider::ModelRequest,
    ) -> Result<lh_core::testing::provider::ModelResponse, lh_core::testing::provider::ProviderError>
    {
        if self.calls.fetch_add(1, Ordering::Relaxed) == 0 {
            Ok(lh_core::testing::provider::ModelResponse {
                text: None,
                tool_calls: vec![lh_core::testing::provider::ToolCall {
                    call_id: "wf-call".to_owned(),
                    tool_name: "workflow".to_owned(),
                    arguments: serde_json::json!({
                        "script": self.script,
                        "name": "model-test",
                        "arguments": {"x": 1},
                    })
                    .to_string(),
                }],
                usage: None,
                ..Default::default()
            })
        } else {
            Ok(lh_core::testing::provider::ModelResponse {
                text: Some("parent done".to_owned()),
                tool_calls: Vec::new(),
                usage: None,
                ..Default::default()
            })
        }
    }
}

#[tokio::test]
async fn a_model_script_is_approved_before_any_child_and_recorded() {
    let fixture = Fixture::new();
    fixture.push("recorded child", "RC");
    let script = r#"return agent({prompt = "recorded child"})"#;
    let answerer = Arc::new(TestAnswerer::new(Arc::clone(&fixture.context.log)));
    let configuration = fixture
        .context
        .configuration(DEFAULT_MODEL)
        .await;
    let user = bootstrap::open_user_database(&fixture.context.home);
    let empty = lh_core::testing::extensions::LoadedExtensions {
        extensions: Vec::new(),
        errors: Vec::new(),
    };
    bootstrap::build_catalog_fetcher(&user, &empty)
        .fetch(&fixture.context.declaration(), Vec::new(), TimestampMs(1))
        .await
        .unwrap();
    let runner = bootstrap::open_runner(
        &fixture.context.root,
        bootstrap::open_project_database(&fixture.context.root),
        &fixture.context.parent_id,
        lh_core::testing::session::turn_loop::SessionCapabilities {
            provider: Arc::new(WorkflowCallProvider {
                script: script.to_owned(),
                calls: AtomicU64::new(0),
            }),
            reviewer: Arc::new(AllowAllReviewer),
            answerer: Arc::clone(&answerer) as Arc<dyn lh_core::testing::tools::Answerer>,
            asker: Arc::new(lh_core::UnavailableAsker),
            tools: lh_core::testing::tools::ToolRegistry::new(),
            extensions: None,
            events: Arc::clone(&fixture.context.events) as Arc<dyn lh_core::EventSink>,
            model: "stub".to_owned(),
            thinking: 0.0,
            configuration,
            catalog: bootstrap::open_catalog_store(&user),
            apply_provider: None,
            apply_model: None,
            provider_factory: Some(fixture.context.factory().await),
        },
        TimestampMs(1),
    )
    .await
    .unwrap();
    runner.submit("run a workflow", TimestampMs(1)).await.unwrap();
    let mut now = || now();
    runner.run_turns(&mut now).await.unwrap();
    assert_eq!(
        *answerer.prompts.lock().unwrap(),
        vec!["workflow-script".to_owned()]
    );
    assert!(answerer
        .script_approved_before_children
        .load(Ordering::SeqCst));
    let run_id = fixture
        .context
        .events
        .snapshot()
        .iter()
        .find_map(|event| match event {
            SessionEvent::WorkflowStarted { workflow } => Some(workflow.run_id.clone()),
            _ => None,
        })
        .expect("the run started");
    let store = WorkflowStore::new(&fixture.context.parent_database().await);
    let record = store.run(&run_id).await.unwrap().unwrap();
    assert_eq!(record.script, script);
    assert_eq!(record.origin, lh_core::testing::workflows::WorkflowOrigin::Model);
    assert_eq!(record.arguments, r#"{"x":1}"#);
    assert_eq!(record.state, WorkflowRunState::Completed);
    assert_eq!(record.result.as_deref(), Some("RC"));
}
