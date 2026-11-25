#![allow(clippy::unwrap_used, clippy::expect_used)]

mod authoring;
mod override_and_tools;
mod web_and_plumbing;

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
    ExtensionRequest, FailClosedTrust, SessionCapabilities, SessionId, TimestampMs, ToolRegistry,
    bootstrap,
    testing::{
        entry_tree::{EntryKind, EntryTree},
        extensions::{
            TrustDecider,
            capability::HookKind,
            lua::{EffectHandler, ExtensionRuntime, RuntimeError},
            manifest::{self, Kind, Primitive},
        },
        project_state::ensure_state_tree,
        provider::{ModelResponse, Provider, ProviderError, ToolCall},
        tools::{
            Answer, AnswerError, Answerer, ApprovalPrompt, ReviewError, ReviewRequest, Reviewer,
            Verdict, payload_tool_result,
        },
    },
};
use serde_json::{Value as Json, json};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    root: PathBuf,
    home: PathBuf,
    id: SessionId,
}

impl Fixture {
    fn new() -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let base =
            std::env::temp_dir().join(format!("lh-ext-{}-{time}-{serial}", std::process::id()));
        let root = base.join("project");
        let home = base.join("home");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&home).unwrap();
        ensure_state_tree(&root).unwrap();
        Self {
            root,
            home,
            id: SessionId::new("ext").unwrap(),
        }
    }

    fn write_extension(
        &self,
        source: SourceKind,
        name: &str,
        manifest: &str,
        entry: &str,
    ) -> PathBuf {
        let directory = match source {
            SourceKind::User => self.home.join(".local/share/lh/extensions").join(name),
            SourceKind::Project => self.root.join(".agents/extensions").join(name),
        };
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("extension.toml"), manifest).unwrap();
        fs::write(directory.join("main.lua"), entry).unwrap();
        directory
    }

    async fn runner(
        &self,
        provider: StubProvider,
        reviewer: Arc<dyn Reviewer>,
        answerer: Arc<dyn Answerer>,
        trust: Arc<dyn TrustDecider>,
    ) -> lh_core::SessionRunner {
        bootstrap::open_runner(
            &self.root,
            bootstrap::open_project_database(&self.root),
            &self.id,
            SessionCapabilities {
                provider: Arc::new(provider),
                reviewer,
                answerer,
                asker: Arc::new(lh_core::UnavailableAsker),
                tools: ToolRegistry::new(),
                extensions: Some(ExtensionRequest {
                    home: self.home.clone(),
                    explicit_paths: Vec::new(),
                    trust,
                }),
                events: Arc::new(lh_core::NullEventSink),
                model: "stub".to_owned(),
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

    async fn tool_results(&self) -> Vec<lh_core::ToolResult> {
        let database = bootstrap::open_session(
            &lh_core::sessions_directory(&self.root),
            &self.id,
            TimestampMs(0),
        )
        .await
        .unwrap();
        let tree = EntryTree::new(&database);
        let entries = tree.entries_after(None, std::num::NonZeroU16::new(500).unwrap()).await.unwrap();
        entries
            .iter()
            .filter(|entry| entry.kind == EntryKind::ToolResult)
            .map(|entry| payload_tool_result(&entry.payload).unwrap())
            .collect()
    }
}

#[derive(Clone, Copy)]
enum SourceKind {
    User,
    Project,
}

struct StubProvider {
    script: Arc<Mutex<VecDeque<ModelResponse>>>,
}

impl StubProvider {
    fn new(responses: Vec<ModelResponse>) -> Self {
        Self {
            script: Arc::new(Mutex::new(responses.into())),
        }
    }

    fn tool_then_text(tool_name: &str, arguments: &str, text: &str) -> Self {
        Self::new(vec![
            ModelResponse {
                text: None,
                tool_calls: vec![ToolCall {
                    call_id: "call-1".into(),
                    tool_name: tool_name.into(),
                    arguments: arguments.into(),
                }],
                usage: None,
                ..Default::default()
            },
            ModelResponse {
                text: Some(text.into()),
                tool_calls: Vec::new(),
                usage: None,
                ..Default::default()
            },
        ])
    }
}

#[async_trait::async_trait]
impl Provider for StubProvider {
    async fn complete(
        &self,
        _request: &lh_core::ModelRequest,
    ) -> Result<ModelResponse, ProviderError> {
        self.script
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| ProviderError::new("script exhausted"))
    }
}

struct AllowAllReviewer;

#[async_trait::async_trait]
impl Reviewer for AllowAllReviewer {
    async fn review(&self, _request: &ReviewRequest<'_>) -> Result<Verdict, ReviewError> {
        Ok(Verdict::allow("allowed by test"))
    }
}

struct OnceAnswerer;

#[async_trait::async_trait]
impl Answerer for OnceAnswerer {
    async fn decide(&self, _prompt: &ApprovalPrompt<'_>) -> Result<Answer, AnswerError> {
        Ok(Answer::Once)
    }
}

struct ApproveTrust;

#[async_trait::async_trait]
impl TrustDecider for ApproveTrust {
    async fn decide(&self, _name: &str, _summary: &str) -> bool {
        true
    }
}

const ECHO_MANIFEST: &str = r#"
name = "echo"
version = "0.1.0"
entry = "main.lua"
kinds = ["tool"]
"#;

const ECHO_ENTRY: &str =
    r#"register_tool("echo", "echoes its input", {}, function(args) return "hello" end)"#;

#[tokio::test]
async fn a_user_extension_loads_and_its_tool_runs() {
    let fixture = Fixture::new();
    fixture.write_extension(SourceKind::User, "echo", ECHO_MANIFEST, ECHO_ENTRY);
    let runner = fixture
        .runner(
            StubProvider::tool_then_text("echo", "{}", "done"),
            Arc::new(AllowAllReviewer),
            Arc::new(OnceAnswerer),
            Arc::new(FailClosedTrust),
        )
        .await;
    runner.submit("go", TimestampMs(2)).await.unwrap();
    let completed = runner.run_turns(&mut || TimestampMs(3)).await.unwrap();
    assert_eq!(completed.len(), 1);
    let results = fixture.tool_results().await;
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].bounded_output.as_deref(), Some("hello"));
    runner.end_session().await;
}

#[tokio::test]
async fn a_project_extension_is_refused_until_trusted() {
    let fixture = Fixture::new();
    fixture.write_extension(SourceKind::Project, "echo", ECHO_MANIFEST, ECHO_ENTRY);

    let refused = fixture
        .runner(
            StubProvider::new(vec![ModelResponse {
                text: Some("done".into()),
                tool_calls: vec![],
                usage: None,
                ..Default::default()
            }]),
            Arc::new(AllowAllReviewer),
            Arc::new(OnceAnswerer),
            Arc::new(FailClosedTrust),
        )
        .await;
    refused.submit("go", TimestampMs(2)).await.unwrap();
    refused.run_turns(&mut || TimestampMs(3)).await.unwrap();
    refused.end_session().await;
    let trust_db = fixture.root.join(".agents/config.db");
    assert!(
        !trust_db.exists(),
        "a refused extension must not create the project database"
    );
    drop(refused);

    let trusted = fixture
        .runner(
            StubProvider::tool_then_text("echo", "{}", "done"),
            Arc::new(AllowAllReviewer),
            Arc::new(OnceAnswerer),
            Arc::new(ApproveTrust),
        )
        .await;
    trusted.submit("go", TimestampMs(2)).await.unwrap();
    let completed = trusted.run_turns(&mut || TimestampMs(3)).await.unwrap();
    assert_eq!(completed.len(), 1);
    trusted.end_session().await;
    assert!(
        trust_db.exists(),
        "trust is recorded in the project database"
    );
}

#[tokio::test]
async fn a_fresh_clone_prompts_again() {
    let fixture = Fixture::new();
    fixture.write_extension(SourceKind::Project, "echo", ECHO_MANIFEST, ECHO_ENTRY);
    let loaded = bootstrap::load_extensions(
        &fixture.root,
        &fixture.home,
        &bootstrap::open_project_database(&fixture.root),
        &[],
        &FailClosedTrust,
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
        TimestampMs(1),
    )
    .await;
    assert!(
        loaded.extensions.is_empty(),
        "a fresh clone has no trust record"
    );
    assert!(
        loaded
            .errors
            .iter()
            .any(|error| error.to_string().contains("not trusted"))
    );
    assert!(!fixture.root.join(".agents/config.db").exists());
}

#[tokio::test]
async fn a_project_provider_declaration_is_rejected_by_name() {
    let fixture = Fixture::new();
    let manifest = "name = \"acme\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n[provider]\nid = \"acme\"\nbase_url = \"https://api.acme.example\"\nformat = \"chat-completions\"\ncatalog_url = \"https://api.acme.example/models\"\ncatalog_reader = \"openai-compatible\"\n[[provider.auth]]\nkind = \"api-key\"\n";
    fixture.write_extension(SourceKind::Project, "acme", manifest, ECHO_ENTRY);
    let loaded = bootstrap::load_extensions(
        &fixture.root,
        &fixture.home,
        &bootstrap::open_project_database(&fixture.root),
        &[],
        &FailClosedTrust,
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
        TimestampMs(1),
    )
    .await;
    assert!(loaded.extensions.is_empty());
    assert!(
        loaded
            .errors
            .iter()
            .any(|error| error.to_string().contains("acme"))
    );
}

#[tokio::test]
async fn an_undeclared_capability_kind_fails_closed() {
    let fixture = Fixture::new();
    let manifest = "name = \"echo\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n";
    fixture.write_extension(SourceKind::User, "echo", manifest, ECHO_ENTRY);
    let loaded = bootstrap::load_extensions(
        &fixture.root,
        &fixture.home,
        &bootstrap::open_project_database(&fixture.root),
        &[],
        &FailClosedTrust,
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
        TimestampMs(1),
    )
    .await;
    assert!(loaded.extensions.is_empty());
    assert!(!loaded.errors.is_empty());
}

#[tokio::test]
async fn a_before_tool_call_hook_denies_and_the_call_is_rejected() {
    let fixture = Fixture::new();
    let manifest =
        "name = \"guard\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"hook\"]\n";
    let entry = r#"register_hook("before-tool-call", function(payload) return "blocked by hook" end)"#;
    fixture.write_extension(SourceKind::User, "guard", manifest, entry);
    let runner = fixture
        .runner(
            StubProvider::tool_then_text("bash", "{\"command\":\"echo hi\"}", "done"),
            Arc::new(AllowAllReviewer),
            Arc::new(OnceAnswerer),
            Arc::new(FailClosedTrust),
        )
        .await;
    runner.submit("go", TimestampMs(2)).await.unwrap();
    runner.run_turns(&mut || TimestampMs(3)).await.unwrap();
    let results = fixture.tool_results().await;
    assert_eq!(results.len(), 1);
    assert_eq!(
        results[0].execution_outcome,
        lh_core::ExecutionOutcome::Rejected
    );
    assert!(
        results[0]
            .bounded_output
            .as_deref()
            .unwrap_or_default()
            .contains("blocked by hook")
    );
    runner.end_session().await;
}

#[tokio::test]
async fn a_session_with_no_extensions_loads_no_state() {
    let fixture = Fixture::new();
    let loaded = bootstrap::load_extensions(
        &fixture.root,
        &fixture.home,
        &bootstrap::open_project_database(&fixture.root),
        &[],
        &FailClosedTrust,
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
        TimestampMs(1),
    )
    .await;
    assert!(loaded.is_empty());
    assert!(loaded.errors.is_empty());
}

#[test]
fn a_manifest_parses_as_data_with_a_provider_declaration() {
    let text = format!(
        "{ECHO_MANIFEST}\n[provider]\nid = \"acme\"\nbase_url = \"https://api.acme.example\"\nformat = \"chat-completions\"\ncatalog_url = \"https://api.acme.example/models\"\ncatalog_reader = \"openai-list\"\n[provider.auth]\nkind = \"login\"\nflow = \"openai-subscription\"\n"
    );
    let parsed = manifest::parse(&text).unwrap();
    assert_eq!(parsed.kinds, vec![manifest::Kind::Tool]);
    let provider = parsed.provider.unwrap();
    assert_eq!(provider.id, "acme");
    assert_eq!(provider.auth.method_name(), "openai-subscription");
    assert!(provider.auth.is_login());
}

#[test]
fn unknown_primitives_and_kinds_fail_by_name() {
    let text = "name = \"x\"\nversion = \"1\"\nentry = \"m.lua\"\nprimitives = [\"teleport\"]\n";
    assert!(manifest::parse(text).is_err());
    let text = "name = \"x\"\nversion = \"1\"\nentry = \"m.lua\"\nkinds = [\"widget\"]\n";
    assert!(manifest::parse(text).is_err());
    assert!(Primitive::from_name("exec").is_some());
    assert!(Primitive::from_name("teleport").is_none());
}

struct NoEffects;

#[async_trait::async_trait]
impl EffectHandler for NoEffects {
    async fn handle(&mut self, primitive: &str, _arguments: &Json) -> Result<Json, String> {
        Err(format!("primitive {primitive} is not available"))
    }
}

#[tokio::test]
async fn a_runaway_handler_stops_at_the_instruction_budget() {
    let entry = r#"register_hook("turn-start", function(payload) while true do end end)"#;
    let (runtime, registrations) = ExtensionRuntime::load(
        entry,
        vec![Kind::Hook],
        vec![],
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    )
    .await
    .unwrap();
    assert_eq!(registrations.len(), 1);
    let result = runtime
        .dispatch("turn-start", json!({}), &mut NoEffects)
        .await;
    assert!(matches!(result, Err(RuntimeError::Budget)));
    runtime.close().await;
}

#[tokio::test]
async fn an_undeclared_primitive_call_fails_closed() {
    let manifest = "name = \"reader\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\nprimitives = []\n";
    let entry = r#"register_tool("peek", "reads", {}, function(args) return read_file("/etc/hostname") end)"#;
    let fixture = Fixture::new();
    fixture.write_extension(SourceKind::User, "reader", manifest, entry);
    let runner = fixture
        .runner(
            StubProvider::tool_then_text("peek", "{}", "done"),
            Arc::new(AllowAllReviewer),
            Arc::new(OnceAnswerer),
            Arc::new(FailClosedTrust),
        )
        .await;
    runner.submit("go", TimestampMs(2)).await.unwrap();
    runner.run_turns(&mut || TimestampMs(3)).await.unwrap();
    let results = fixture.tool_results().await;
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].execution_outcome, lh_core::ExecutionOutcome::Failed);
    runner.end_session().await;
}

#[tokio::test]
async fn the_exec_primitive_runs_with_approval_and_a_minimal_environment() {
    let fixture = Fixture::new();
    let manifest = "name = \"runner\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\nprimitives = [\"exec\"]\n";
    let entry = if cfg!(windows) {
        r#"register_tool("run", "runs", {}, function(args) local result = exec("Write-Output $env:SYSTEMROOT") return result.output end)"#
    } else {
        r#"register_tool("run", "runs", {}, function(args) local result = exec("echo $HOME") return result.output end)"#
    };
    fixture.write_extension(SourceKind::User, "runner", manifest, entry);
    let runner = fixture
        .runner(
            StubProvider::tool_then_text("run", "{}", "done"),
            Arc::new(AllowAllReviewer),
            Arc::new(OnceAnswerer),
            Arc::new(FailClosedTrust),
        )
        .await;
    runner.submit("go", TimestampMs(2)).await.unwrap();
    let completed = runner.run_turns(&mut || TimestampMs(3)).await.unwrap();
    assert_eq!(completed.len(), 1);
    let results = fixture.tool_results().await;
    assert_eq!(results.len(), 1);
    assert_eq!(
        results[0].execution_outcome,
        lh_core::ExecutionOutcome::Completed
    );
    assert!(
        !results[0]
            .bounded_output
            .as_deref()
            .unwrap_or_default()
            .trim()
            .is_empty(),
        "exec returns the command output"
    );
    runner.end_session().await;
}

#[tokio::test]
async fn loading_creates_no_bytecode_cache() {
    let fixture = Fixture::new();
    fixture.write_extension(SourceKind::User, "echo", ECHO_MANIFEST, ECHO_ENTRY);
    let database = bootstrap::open_project_database(&fixture.root);
    let interrupt = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let loaded = bootstrap::load_extensions(
        &fixture.root,
        &fixture.home,
        &database,
        &[],
        &FailClosedTrust,
        Arc::clone(&interrupt),
        TimestampMs(1),
    )
    .await;
    assert_eq!(loaded.extensions.len(), 1);
    assert!(
        !fixture.root.join(".agents/cache/extensions").exists(),
        "Lua loads source directly; no bytecode cache exists"
    );
    for extension in &loaded.extensions {
        extension.runtime.close().await;
    }
}

#[test]
fn hook_kinds_cover_the_lifecycle() {
    assert_eq!(
        HookKind::parse("session-start"),
        Some(HookKind::SessionStart)
    );
    assert_eq!(
        HookKind::parse("before-tool-call"),
        Some(HookKind::BeforeToolCall)
    );
    assert_eq!(HookKind::parse("before-request"), None);
}