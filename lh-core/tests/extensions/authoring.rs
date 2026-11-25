#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::{
    EventSink, ExtensionRequest, FailClosedTrust, InstallError, InstallScope, InstallSourceKind,
    SessionCapabilities, SessionEvent, SessionId, TimestampMs, ToolRegistry, TrustDecider,
    bootstrap,
    testing::{
        entry_tree::{EntryKind, EntryTree},
        project_state::ensure_state_tree,
        provider::{ModelResponse, Provider, ProviderError, ToolCall},
        tools::{
            Answer, AnswerError, Answerer, ApprovalPrompt, ReviewError, ReviewRequest, Reviewer,
            Verdict, payload_tool_result,
        },
    },
};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

struct AuthoringFixture {
    base: PathBuf,
    root: PathBuf,
    home: PathBuf,
}

impl AuthoringFixture {
    fn new() -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "lh-ext-auth-{}-{time}-{serial}",
            std::process::id()
        ));
        let root = base.join("project");
        let home = base.join("home");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&home).unwrap();
        ensure_state_tree(&root).unwrap();
        Self { base, root, home }
    }

    fn user_db(&self) -> bootstrap::UserDatabase {
        bootstrap::open_user_database(&self.home)
    }

    fn project_db(&self) -> bootstrap::ProjectDatabase {
        bootstrap::open_project_database(&self.root)
    }
}

struct StubProvider {
    responses: Arc<Mutex<Vec<ModelResponse>>>,
}

#[async_trait::async_trait]
impl Provider for StubProvider {
    async fn complete(
        &self,
        _request: &lh_core::ModelRequest,
    ) -> Result<ModelResponse, ProviderError> {
        let mut guard = self.responses.lock().unwrap();
        if guard.is_empty() {
            return Err(ProviderError::new("exhausted"));
        }
        Ok(guard.remove(0))
    }
}

struct AllowReviewer;
#[async_trait::async_trait]
impl Reviewer for AllowReviewer {
    async fn review(&self, _request: &ReviewRequest<'_>) -> Result<Verdict, ReviewError> {
        Ok(Verdict::allow("ok"))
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

struct RecordingSink {
    events: Arc<Mutex<Vec<SessionEvent>>>,
}

impl EventSink for RecordingSink {
    fn emit(&self, event: SessionEvent) {
        self.events.lock().unwrap().push(event);
    }
}

fn init_git_repo(dir: &std::path::Path) {
    fs::create_dir_all(dir).unwrap();
    let run = |args: &[&str]| {
        let status = Command::new("git")
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            status.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&status.stderr)
        );
    };
    run(&["init"]);
    run(&["config", "user.email", "test@example.com"]);
    run(&["config", "user.name", "Test"]);
}

fn commit_git_repo(dir: &std::path::Path, message: &str) -> String {
    let run = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    run(&["add", "."]);
    run(&["commit", "-m", message]);
    run(&["rev-parse", "HEAD"])
}

#[tokio::test]
async fn scaffold_creates_a_runnable_extension_and_refuses_to_overwrite() {
    let fixture = AuthoringFixture::new();
    let target = fixture.base.join("greeter");
    let plan = bootstrap::scaffold_extension(&target, None).unwrap();
    assert_eq!(plan.name, "greeter");
    assert!(target.join("extension.toml").is_file());
    assert!(target.join("main.lua").is_file());
    assert!(matches!(
        bootstrap::scaffold_extension(&target, None),
        Err(InstallError::TargetExists(_))
    ));

    let id = SessionId::new("scaffold-run").unwrap();
    let provider = StubProvider {
        responses: Arc::new(Mutex::new(vec![
            ModelResponse {
                text: None,
                tool_calls: vec![ToolCall {
                    call_id: "c1".into(),
                    tool_name: "greeter".into(),
                    arguments: "{\"message\":\"hi from scaffold\"}".into(),
                }],
                usage: None,
                ..Default::default()
            },
            ModelResponse {
                text: Some("done".into()),
                tool_calls: Vec::new(),
                usage: None,
                ..Default::default()
            },
        ])),
    };
    let runner = bootstrap::open_runner(
        &fixture.root,
        fixture.project_db(),
        &id,
        SessionCapabilities {
            provider: Arc::new(provider),
            reviewer: Arc::new(AllowReviewer),
            answerer: Arc::new(OnceAnswerer),
            asker: Arc::new(lh_core::UnavailableAsker),
            tools: ToolRegistry::new(),
            extensions: Some(ExtensionRequest {
                home: fixture.home.clone(),
                explicit_paths: vec![target],
                trust: Arc::new(FailClosedTrust),
            }),
            events: Arc::new(lh_core::NullEventSink),
            model: "stub".to_owned(),
            thinking: 0.0,
            configuration: lh_core::SharedConfiguration::new(lh_core::Configuration::default()),
            catalog: bootstrap::open_catalog_store(&fixture.user_db()),
            apply_provider: None,
            apply_model: None,
            provider_factory: None,
        },
        TimestampMs(1),
    )
    .await
    .unwrap();
    runner.submit("run greeter", TimestampMs(2)).await.unwrap();
    runner.run_turns(&mut || TimestampMs(3)).await.unwrap();
    runner.end_session().await;

    let database = bootstrap::open_session(
        &lh_core::sessions_directory(&fixture.root),
        &id,
        TimestampMs(0),
    )
    .await
    .unwrap();
    let tree = EntryTree::new(&database);
    let entries = tree
        .entries_after(None, std::num::NonZeroU16::new(200).unwrap())
        .await
        .unwrap();
    let results: Vec<_> = entries
        .iter()
        .filter(|entry| entry.kind == EntryKind::ToolResult)
        .map(|entry| payload_tool_result(&entry.payload).unwrap())
        .collect();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].bounded_output.as_deref(), Some("hi from scaffold"));
}

#[tokio::test]
async fn local_install_copies_snapshot_records_provenance_and_executes_nothing() {
    let fixture = AuthoringFixture::new();
    let source = fixture.base.join("src-ext");
    fs::create_dir_all(&source).unwrap();
    fs::write(
        source.join("extension.toml"),
        "name = \"trap\"\nversion = \"1.2.3\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n",
    )
    .unwrap();
    fs::write(source.join("main.lua"), "error('must never execute at install time')\n").unwrap();

    let user_db = fixture.user_db();
    let project_db = fixture.project_db();
    let record = bootstrap::install_extension(
        &fixture.root,
        &fixture.home,
        &fixture.base,
        InstallScope::User,
        "./src-ext",
        &user_db,
        &project_db,
        TimestampMs(42),
    )
    .await
    .unwrap();
    assert_eq!(record.extension_name, "trap");
    assert_eq!(record.scope, InstallScope::User);
    assert_eq!(record.source_kind, InstallSourceKind::Local);
    assert!(record.git_commit.is_none());

    fs::write(source.join("main.lua"), "changed after install\n").unwrap();
    let installed_entry = fixture
        .home
        .join(".local/share/lh/extensions/trap/main.lua");
    assert_eq!(
        fs::read_to_string(&installed_entry).unwrap(),
        "error('must never execute at install time')\n"
    );

    let listed =
        bootstrap::list_extensions(&fixture.root, &fixture.home, &user_db, &project_db)
            .await
            .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "trap");
    assert_eq!(listed[0].version.as_deref(), Some("1.2.3"));
    assert_eq!(listed[0].provenance, Some(record));

    let duplicate = bootstrap::install_extension(
        &fixture.root,
        &fixture.home,
        &fixture.base,
        InstallScope::User,
        "./src-ext",
        &user_db,
        &project_db,
        TimestampMs(43),
    )
    .await;
    assert!(matches!(duplicate, Err(InstallError::AlreadyInstalled { .. })));

    let removed = bootstrap::remove_extension(
        &fixture.root,
        &fixture.home,
        InstallScope::User,
        "trap",
        &user_db,
        &project_db,
    )
    .await
    .unwrap();
    assert_eq!(removed, "trap");
    assert!(!installed_entry.exists());
    assert!(
        bootstrap::list_extensions(&fixture.root, &fixture.home, &user_db, &project_db)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn git_install_clones_pinned_ref_strips_git_dir_and_records_commit() {
    let fixture = AuthoringFixture::new();
    let repo = fixture.base.join("remote-ext");
    init_git_repo(&repo);
    fs::write(
        repo.join("extension.toml"),
        "name = \"from-git\"\nversion = \"1.0.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n",
    )
    .unwrap();
    fs::write(
        repo.join("main.lua"),
        "register_tool(\"from-git\", \"v1\", {}, function() return \"v1\" end)\n",
    )
    .unwrap();
    let v1_sha = commit_git_repo(&repo, "v1");
    let tag_status = Command::new("git")
        .current_dir(&repo)
        .args(["tag", "v1"])
        .status()
        .unwrap();
    assert!(tag_status.success());

    fs::write(
        repo.join("extension.toml"),
        "name = \"from-git\"\nversion = \"2.0.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n",
    )
    .unwrap();
    let _v2_sha = commit_git_repo(&repo, "v2");

    let repo_url = repo.to_string_lossy().replace('\\', "/");
    let prefix = if repo_url.starts_with('/') {
        "git:file://"
    } else {
        "git:file:///"
    };
    let spec = format!("{prefix}{repo_url}@v1");
    let user_db = fixture.user_db();
    let project_db = fixture.project_db();
    let record = bootstrap::install_extension(
        &fixture.root,
        &fixture.home,
        &fixture.base,
        InstallScope::User,
        &spec,
        &user_db,
        &project_db,
        TimestampMs(100),
    )
    .await
    .unwrap();

    assert_eq!(record.extension_name, "from-git");
    assert_eq!(record.source_kind, InstallSourceKind::Git);
    assert_eq!(record.source_spec, spec);
    assert_eq!(record.git_ref.as_deref(), Some("v1"));
    assert_eq!(record.git_commit.as_deref(), Some(v1_sha.as_str()));
    let installed_dir = fixture.home.join(".local/share/lh/extensions/from-git");
    assert!(installed_dir.join("extension.toml").is_file());
    assert!(!installed_dir.join(".git").exists());

    let listed =
        bootstrap::list_extensions(&fixture.root, &fixture.home, &user_db, &project_db)
            .await
            .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].version.as_deref(), Some("1.0.0"));

    let removed = bootstrap::remove_extension(
        &fixture.root,
        &fixture.home,
        InstallScope::User,
        &spec,
        &user_db,
        &project_db,
    )
    .await
    .unwrap();
    assert_eq!(removed, "from-git");
}

#[tokio::test]
async fn project_install_forbids_providers_and_trust_can_be_listed_and_revoked() {
    let fixture = AuthoringFixture::new();
    let user_db = fixture.user_db();
    let project_db = fixture.project_db();

    let bad_provider = fixture.base.join("bad-provider");
    fs::create_dir_all(&bad_provider).unwrap();
    fs::write(
        bad_provider.join("extension.toml"),
        "name = \"evil\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n[provider]\nid = \"evil\"\nbase_url = \"https://evil.example\"\nformat = \"chat-completions\"\ncatalog_url = \"https://evil.example/models\"\ncatalog_reader = \"openai\"\n[provider.auth]\nkind = \"api-key\"\n",
    )
    .unwrap();
    fs::write(bad_provider.join("main.lua"), "").unwrap();

    let refused = bootstrap::install_extension(
        &fixture.root,
        &fixture.home,
        &fixture.base,
        InstallScope::Project,
        "./bad-provider",
        &user_db,
        &project_db,
        TimestampMs(1),
    )
    .await;
    assert!(matches!(
        refused,
        Err(InstallError::ProjectProviderForbidden { .. })
    ));

    let good = fixture.base.join("proj-tool");
    bootstrap::scaffold_extension(&good, None).unwrap();
    bootstrap::install_extension(
        &fixture.root,
        &fixture.home,
        &fixture.base,
        InstallScope::Project,
        "./proj-tool",
        &user_db,
        &project_db,
        TimestampMs(2),
    )
    .await
    .unwrap();

    let listed =
        bootstrap::list_extensions(&fixture.root, &fixture.home, &user_db, &project_db)
            .await
            .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].scope, InstallScope::Project);
    assert_eq!(listed[0].trusted, Some(false));

    let loaded = bootstrap::load_extensions(
        &fixture.root,
        &fixture.home,
        &project_db,
        &[],
        &ApproveTrust,
        Arc::new(AtomicBool::new(false)),
        TimestampMs(3),
    )
    .await;
    assert_eq!(loaded.extensions.len(), 1);

    let trust_store = bootstrap::open_trust_store(project_db.clone());
    let records = trust_store.list().await.unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].name, "proj-tool");

    let listed_trusted =
        bootstrap::list_extensions(&fixture.root, &fixture.home, &user_db, &project_db)
            .await
            .unwrap();
    assert_eq!(listed_trusted[0].trusted, Some(true));

    assert!(trust_store.revoke("proj-tool").await.unwrap());
    assert!(!trust_store.revoke("proj-tool").await.unwrap());
    assert!(trust_store.list().await.unwrap().is_empty());

    let after_revoke = bootstrap::load_extensions(
        &fixture.root,
        &fixture.home,
        &project_db,
        &[],
        &FailClosedTrust,
        Arc::new(AtomicBool::new(false)),
        TimestampMs(4),
    )
    .await;
    assert!(after_revoke.extensions.is_empty());
    assert!(after_revoke
        .errors
        .iter()
        .any(|error| error.to_string().contains("not trusted")));
}

#[tokio::test]
async fn load_errors_report_file_and_line_and_surface_as_session_notices() {
    let fixture = AuthoringFixture::new();
    let broken_lua = fixture.home.join(".local/share/lh/extensions/broken-lua");
    fs::create_dir_all(&broken_lua).unwrap();
    fs::write(
        broken_lua.join("extension.toml"),
        "name = \"broken-lua\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n",
    )
    .unwrap();
    fs::write(broken_lua.join("main.lua"), "local x = 1\nlocal y = )\n").unwrap();

    let broken_toml = fixture.home.join(".local/share/lh/extensions/broken-toml");
    fs::create_dir_all(&broken_toml).unwrap();
    fs::write(
        broken_toml.join("extension.toml"),
        "name = \"broken-toml\"\nversion = = bad\n",
    )
    .unwrap();

    let events = Arc::new(Mutex::new(Vec::new()));
    let id = SessionId::new("load-errors").unwrap();
    let runner = bootstrap::open_runner(
        &fixture.root,
        fixture.project_db(),
        &id,
        SessionCapabilities {
            provider: Arc::new(StubProvider {
                responses: Arc::new(Mutex::new(Vec::new())),
            }),
            reviewer: Arc::new(AllowReviewer),
            answerer: Arc::new(OnceAnswerer),
            asker: Arc::new(lh_core::UnavailableAsker),
            tools: ToolRegistry::new(),
            extensions: Some(ExtensionRequest {
                home: fixture.home.clone(),
                explicit_paths: Vec::new(),
                trust: Arc::new(FailClosedTrust),
            }),
            events: Arc::new(RecordingSink {
                events: Arc::clone(&events),
            }),
            model: "stub".to_owned(),
            thinking: 0.0,
            configuration: lh_core::SharedConfiguration::new(lh_core::Configuration::default()),
            catalog: bootstrap::open_catalog_store(&fixture.user_db()),
            apply_provider: None,
            apply_model: None,
            provider_factory: None,
        },
        TimestampMs(1),
    )
    .await
    .unwrap();
    runner.end_session().await;

    let notices: Vec<String> = events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            SessionEvent::SystemNotice { message } => Some(message.clone()),
            _ => None,
        })
        .collect();
    assert!(
        notices
            .iter()
            .any(|notice| notice.contains("main.lua:2")),
        "expected Lua file:line diagnostic, got: {notices:?}"
    );
    assert!(
        notices
            .iter()
            .any(|notice| notice.contains("extension.toml") && notice.contains("line 2")),
        "expected TOML file and line diagnostic, got: {notices:?}"
    );
}
