#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::{
    ExecutionOutcome, ExtensionRequest, FailClosedTrust, InstallError, InstallScope, ModelRequest,
    ModelResponse, Provider, ProviderError, SessionCapabilities, SessionId, TimestampMs,
    ToolCall, ToolRegistry, TrustDecider, bootstrap,
    testing::{
        entry_tree::{EntryKind, EntryTree},
        project_state::ensure_state_tree,
        tools::{
            Answer, AnswerError, Answerer, ApprovalPrompt, ReviewError, ReviewRequest, Reviewer,
            Verdict, payload_tool_result,
        },
    },
};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

struct OverrideFixture {
    base: PathBuf,
    root: PathBuf,
    home: PathBuf,
}

impl OverrideFixture {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "lh-ext-ovr-{tag}-{}-{nanos}-{serial}",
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

impl Drop for OverrideFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

struct RecordingProvider {
    script: Arc<Mutex<VecDeque<ModelResponse>>>,
    requests: Arc<Mutex<Vec<ModelRequest>>>,
}

impl RecordingProvider {
    fn new(responses: Vec<ModelResponse>) -> Self {
        Self {
            script: Arc::new(Mutex::new(responses.into())),
            requests: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

#[async_trait::async_trait]
impl Provider for RecordingProvider {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        self.requests.lock().unwrap().push(request.clone());
        self.script
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| ProviderError::new("exhausted"))
    }
}

struct AllowReviewer;
#[async_trait::async_trait]
impl Reviewer for AllowReviewer {
    async fn review(&self, _request: &ReviewRequest<'_>) -> Result<Verdict, ReviewError> {
        Ok(Verdict::allow("allowed"))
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

fn write_ext(dir: &Path, name: &str, version: &str, reply: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("extension.toml"),
        format!(
            "name = \"{name}\"\nversion = \"{version}\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n"
        ),
    )
    .unwrap();
    fs::write(
        dir.join("main.lua"),
        format!("register_tool(\"{name}\", \"desc\", {{}}, function() return \"{reply}\" end)\n"),
    )
    .unwrap();
}

fn git_run(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[tokio::test]
async fn precedence_deduplicates_by_name_and_respects_override_layers() {
    let fixture = OverrideFixture::new("prec");
    write_ext(
        &fixture.home.join(".local/share/lh/extensions/demo"),
        "demo",
        "1.0.0",
        "from-user",
    );
    write_ext(
        &fixture.home.join(".local/share/lh/extensions-overrides/demo"),
        "demo",
        "1.1.0",
        "from-user-override",
    );

    let loaded = bootstrap::load_extensions(
        &fixture.root,
        &fixture.home,
        &fixture.project_db(),
        &[],
        &ApproveTrust,
        Arc::new(AtomicBool::new(false)),
        TimestampMs(1),
    )
    .await;
    assert_eq!(loaded.extensions.len(), 1);
    assert_eq!(loaded.extensions[0].name, "demo");
    assert!(
        loaded.extensions[0]
            .directory
            .ends_with("extensions-overrides/demo")
    );

    write_ext(
        &fixture.root.join(".agents/extensions/demo"),
        "demo",
        "2.0.0",
        "from-project",
    );
    let loaded = bootstrap::load_extensions(
        &fixture.root,
        &fixture.home,
        &fixture.project_db(),
        &[],
        &ApproveTrust,
        Arc::new(AtomicBool::new(false)),
        TimestampMs(2),
    )
    .await;
    assert_eq!(loaded.extensions.len(), 1);
    assert!(
        loaded.extensions[0]
            .directory
            .ends_with(".agents/extensions/demo")
    );

    write_ext(
        &fixture.root.join(".agents/extensions-overrides/demo"),
        "demo",
        "2.1.0",
        "from-project-override",
    );
    let untrusted = bootstrap::load_extensions(
        &fixture.root,
        &fixture.home,
        &fixture.project_db(),
        &[],
        &FailClosedTrust,
        Arc::new(AtomicBool::new(false)),
        TimestampMs(3),
    )
    .await;
    assert!(untrusted.extensions.is_empty());
    assert!(
        untrusted
            .errors
            .iter()
            .any(|e| e.to_string().contains("not trusted"))
    );

    let trusted = bootstrap::load_extensions(
        &fixture.root,
        &fixture.home,
        &fixture.project_db(),
        &[],
        &ApproveTrust,
        Arc::new(AtomicBool::new(false)),
        TimestampMs(4),
    )
    .await;
    assert_eq!(trusted.extensions.len(), 1);
    assert!(
        trusted.extensions[0]
            .directory
            .ends_with(".agents/extensions-overrides/demo")
    );

    let explicit = fixture.base.join("explicit-demo");
    write_ext(&explicit, "demo", "3.0.0", "from-explicit");
    let explicit_loaded = bootstrap::load_extensions(
        &fixture.root,
        &fixture.home,
        &fixture.project_db(),
        std::slice::from_ref(&explicit),
        &ApproveTrust,
        Arc::new(AtomicBool::new(false)),
        TimestampMs(5),
    )
    .await;
    assert_eq!(explicit_loaded.extensions.len(), 1);
    assert_eq!(explicit_loaded.extensions[0].directory, explicit);
}

#[tokio::test]
async fn copy_sync_diff_revert_and_fork_preserve_upstream_and_overrides() {
    let fixture = OverrideFixture::new("sync");
    let repo = fixture.base.join("upstream-repo");
    write_ext(&repo, "searcher", "1.0.0", "v1");
    git_run(&repo, &["init"]);
    git_run(&repo, &["config", "user.email", "test@example.com"]);
    git_run(&repo, &["config", "user.name", "Test"]);
    git_run(&repo, &["add", "."]);
    git_run(&repo, &["commit", "-m", "v1"]);

    let repo_url = repo.to_string_lossy().replace('\\', "/");
    let prefix = if repo_url.starts_with('/') {
        "git:file://"
    } else {
        "git:file:///"
    };
    let spec = format!("{prefix}{repo_url}");
    let user_db = fixture.user_db();
    let project_db = fixture.project_db();
    bootstrap::install_extension(
        &fixture.root,
        &fixture.home,
        &fixture.base,
        InstallScope::User,
        &spec,
        &user_db,
        &project_db,
        TimestampMs(10),
    )
    .await
    .unwrap();

    let copied = bootstrap::copy_extension(
        &fixture.root,
        &fixture.home,
        InstallScope::User,
        "searcher",
        None,
    )
    .unwrap();
    assert!(copied.is_override);
    assert!(copied.directory.ends_with("extensions-overrides/searcher"));

    fs::write(
        copied.directory.join("main.lua"),
        "register_tool(\"searcher\", \"custom\", {}, function() return \"custom\" end)\n",
    )
    .unwrap();

    write_ext(&repo, "searcher", "2.0.0", "v2");
    git_run(&repo, &["add", "."]);
    git_run(&repo, &["commit", "-m", "v2"]);

    let synced = bootstrap::sync_extensions(
        &fixture.root,
        &fixture.home,
        InstallScope::User,
        Some("searcher"),
        &user_db,
        &project_db,
        TimestampMs(20),
    )
    .await
    .unwrap();
    assert_eq!(synced.len(), 1);
    assert!(synced[0].changed);
    assert!(synced[0].has_override);

    let upstream_toml = fs::read_to_string(
        fixture
            .home
            .join(".local/share/lh/extensions/searcher/extension.toml"),
    )
    .unwrap();
    assert!(upstream_toml.contains("2.0.0"));
    let override_lua = fs::read_to_string(copied.directory.join("main.lua")).unwrap();
    assert!(override_lua.contains("\"custom\""));

    let diff = bootstrap::diff_extension(
        &fixture.root,
        &fixture.home,
        InstallScope::User,
        "searcher",
    )
    .unwrap();
    assert!(diff.contains("--- upstream/main.lua"));
    assert!(diff.contains("+++ override/main.lua"));
    assert!(diff.contains("-\"v2\"") || diff.contains("-register_tool(\"searcher\", \"desc\""));
    assert!(diff.contains("+register_tool(\"searcher\", \"custom\""));

    let listed = bootstrap::list_extensions(&fixture.root, &fixture.home, &user_db, &project_db)
        .await
        .unwrap();
    assert_eq!(listed.len(), 2);
    let override_entry = listed.iter().find(|e| e.is_override).unwrap();
    assert!(override_entry.shadowed_by.is_none());
    let base_entry = listed.iter().find(|e| !e.is_override).unwrap();
    assert_eq!(base_entry.shadowed_by.as_deref(), Some("user override"));

    let forked = bootstrap::copy_extension(
        &fixture.root,
        &fixture.home,
        InstallScope::User,
        "searcher",
        Some("searcher-fork"),
    )
    .unwrap();
    assert!(!forked.is_override);
    assert_eq!(forked.name, "searcher-fork");
    let fork_toml = fs::read_to_string(forked.directory.join("extension.toml")).unwrap();
    assert!(fork_toml.contains("name = \"searcher-fork\""));

    bootstrap::revert_extension(
        &fixture.root,
        &fixture.home,
        InstallScope::User,
        "searcher",
        &project_db,
    )
    .await
    .unwrap();
    assert!(!copied.directory.exists());
    assert!(matches!(
        bootstrap::revert_extension(
            &fixture.root,
            &fixture.home,
            InstallScope::User,
            "searcher",
            &project_db,
        )
        .await,
        Err(InstallError::OverrideNotFound { .. })
    ));
}

#[tokio::test]
async fn agent_loads_builtin_skill_creates_verifies_and_catches_lua_errors() {
    let fixture = OverrideFixture::new("agent");
    let provider = RecordingProvider::new(vec![
        ModelResponse {
            text: None,
            tool_calls: vec![ToolCall {
                call_id: "c1".into(),
                tool_name: "skill".into(),
                arguments: r#"{"name":"extension-authoring"}"#.into(),
            }],
            ..Default::default()
        },
        ModelResponse {
            text: None,
            tool_calls: vec![ToolCall {
                call_id: "c2".into(),
                tool_name: "extension".into(),
                arguments: serde_json::json!({
                    "action": "create",
                    "name": "ping",
                    "scope": "user",
                    "manifest": "name = \"ping\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n",
                    "entry_content": "register_tool(\"ping\", \"returns pong\", {}, function() return \"pong\" end)\n"
                })
                .to_string(),
            }],
            ..Default::default()
        },
        ModelResponse {
            text: None,
            tool_calls: vec![ToolCall {
                call_id: "c3".into(),
                tool_name: "extension".into(),
                arguments: r#"{"action":"verify","name":"ping","scope":"user"}"#.into(),
            }],
            ..Default::default()
        },
        ModelResponse {
            text: None,
            tool_calls: vec![ToolCall {
                call_id: "c4".into(),
                tool_name: "extension".into(),
                arguments: serde_json::json!({
                    "action": "create",
                    "name": "badlua",
                    "scope": "user",
                    "manifest": "name = \"badlua\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n",
                    "entry_content": "local a = 1\nlocal b = )\n"
                })
                .to_string(),
            }],
            ..Default::default()
        },
        ModelResponse {
            text: None,
            tool_calls: vec![ToolCall {
                call_id: "c5".into(),
                tool_name: "extension".into(),
                arguments: r#"{"action":"verify","name":"badlua","scope":"user"}"#.into(),
            }],
            ..Default::default()
        },
        ModelResponse {
            text: Some("all done".into()),
            ..Default::default()
        },
    ]);
    let requests = Arc::clone(&provider.requests);

    let id = SessionId::new("agent-ext").unwrap();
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
                explicit_paths: Vec::new(),
                trust: Arc::new(FailClosedTrust),
            }),
            events: Arc::new(lh_core::NullEventSink),
            model: "stub/model".to_owned(),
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

    runner.submit("create ping extension", TimestampMs(2)).await.unwrap();
    runner.run_turns(&mut || TimestampMs(3)).await.unwrap();
    runner.end_session().await;

    {
        let captured = requests.lock().unwrap();
        let first_system = captured[0].system.join("\n");
        assert!(first_system.contains("extension-authoring"));
        assert!(
            !first_system.contains("## Manifest schema"),
            "system prompt must carry brief skill index only, not full body"
        );
        let ext_tool_def = captured[0]
            .tools
            .iter()
            .find(|t| t.name == "extension")
            .expect("extension tool registered on parent");
        #[cfg(not(feature = "sandbox"))]
        {
            let schema_str = ext_tool_def.input_schema.to_string();
            assert!(!schema_str.contains("read_file"));
            assert!(!schema_str.contains("write_file"));
        }
        #[cfg(feature = "sandbox")]
        {
            let schema_str = ext_tool_def.input_schema.to_string();
            assert!(schema_str.contains("read_file"));
            assert!(schema_str.contains("write_file"));
        }
    }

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
    assert_eq!(results.len(), 5);
    assert_eq!(results[0].execution_outcome, ExecutionOutcome::Completed);
    assert!(
        results[0]
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("## Manifest schema")
    );
    assert_eq!(results[1].execution_outcome, ExecutionOutcome::Completed);
    assert_eq!(results[2].execution_outcome, ExecutionOutcome::Completed);
    assert!(
        results[2]
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("verified ping 0.1.0")
    );
    assert!(
        results[2]
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("ping (role=general)")
    );
    assert_eq!(results[3].execution_outcome, ExecutionOutcome::Completed);
    assert_eq!(results[4].execution_outcome, ExecutionOutcome::Failed);
    assert!(
        results[4]
            .bounded_output
            .as_deref()
            .unwrap()
            .contains("main.lua:2")
    );
}
