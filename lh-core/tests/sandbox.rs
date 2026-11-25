#![cfg(feature = "sandbox")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The bundled sandbox's guest boundary, proven against a real microVM. These
//! checks require `/dev/kvm` and the microsandbox runtime; without KVM they
//! report a skip and pass trivially. Run with `--features sandbox`. The runtime
//! and guest image cache in the user cache directory, shared across fixtures
//! and runs; the first run downloads them.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use lh_core::{
    SharedConfiguration, bootstrap,
    testing::{
        configuration::WriteScope,
        entry_tree::{EntryKind, EntryTree},
        project_state::{ensure_state_tree, sandbox_cache_directory, sessions_directory},
        provider::ToolCall,
        sandbox::{AccessGrants, GuestBashExecutor, GuestFileAccess, SessionSandbox},
        store::{SessionId, TimestampMs},
        tools::{
            ApprovalGate, BashExecutor, BashRequest, CommandEnvironment, CommandStart,
            DEFAULT_OUTPUT_LIMITS, FileAccess, OwnedBashRequest, RawExit, tool_call_payload,
        },
    },
};

static NEXT: AtomicU64 = AtomicU64::new(0);

fn kvm_available() -> bool {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/kvm")
        .is_ok()
}

struct NoGrants;

#[async_trait::async_trait]
impl AccessGrants for NoGrants {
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

struct Fixture {
    root: PathBuf,
    configuration: SharedConfiguration,
    sandbox: Arc<SessionSandbox>,
}

impl Fixture {
    fn new() -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!("lh-sbx-{}-{time}-{serial}", std::process::id()));
        let root = base.join("work");
        std::fs::create_dir_all(&root).unwrap();
        ensure_state_tree(&root).unwrap();
        let home = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".to_owned()));
        let configuration =
            SharedConfiguration::new(lh_core::Configuration::default());
        let sandbox = Arc::new(SessionSandbox::new(
            root.clone(),
            format!("sbx{serial}"),
            sandbox_cache_directory(&home),
            configuration.clone(),
            Arc::new(NoGrants),
        ));
        Self { root, configuration, sandbox }
    }

    /// Write configuration rows through the real writer and replace the shared
    /// snapshot, so the next guest start resolves them.
    async fn set_rows(&self, rows: &[(&str, &str)]) {
        let home = self.root.parent().unwrap().join("config-home");
        std::fs::create_dir_all(&home).unwrap();
        let mut writer = bootstrap::open_configuration_writer(
            bootstrap::open_project_database(&self.root),
            bootstrap::open_user_database(&home),
            Vec::new(),
        )
        .await
        .unwrap();
        for (key, value) in rows {
            writer
                .set(key, value, WriteScope::Project, TimestampMs(0))
                .await
                .unwrap();
        }
        self.configuration.replace(writer.configuration().clone());
    }

    /// Run as the guest user, the same way the bundled executor dispatches.
    async fn run(&self, command: &str) -> (i32, String) {
        let guest = self.sandbox.guest().await.unwrap();
        let workspace = self.root.display().to_string();
        let user = self.sandbox.host_user().to_owned();
        let output = guest
            .exec_with("bash", move |exec| {
                exec.args(["-c", command])
                    .cwd(workspace)
                    .user(user)
                    .stdin_null()
            })
            .await
            .unwrap();
        let code = output.status().code;
        let text = format!(
            "{}{}",
            output.stdout().unwrap_or_default(),
            output.stderr().unwrap_or_default()
        );
        (code, text)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.root.parent().unwrap());
    }
}

macro_rules! require_kvm {
    () => {
        if !kvm_available() {
            eprintln!("skipped: /dev/kvm is not available");
            return;
        }
    };
}

#[tokio::test]
async fn a_guest_command_runs_and_workspace_reads_and_writes_work() {
    require_kvm!();
    let fixture = Fixture::new();
    let (code, text) = fixture.run("echo hello-from-guest").await;
    assert_eq!(code, 0, "guest echo failed: {text}");
    assert!(text.contains("hello-from-guest"));
    std::fs::write(fixture.root.join("host-file.txt"), "host-data").unwrap();
    let (code, text) = fixture.run("cat host-file.txt").await;
    assert_eq!(code, 0, "guest workspace read failed: {text}");
    assert!(text.contains("host-data"));
    let (code, text) = fixture.run("touch created-in-guest.txt").await;
    assert_eq!(code, 0, "guest workspace write failed: {text}");
    assert!(fixture.root.join("created-in-guest.txt").exists());
    fixture.sandbox.stop().await;
}

#[tokio::test]
async fn a_host_path_outside_the_workspace_is_not_visible_without_a_grant() {
    require_kvm!();
    let fixture = Fixture::new();
    let secret = std::env::temp_dir().join(format!("lh-sbx-secret-{}", std::process::id()));
    std::fs::write(&secret, "host-secret").unwrap();
    let (code, text) = fixture
        .run(&format!("cat {}", secret.display()))
        .await;
    assert_ne!(code, 0, "the host file must not be readable: {text}");
    assert!(!text.contains("host-secret"));
    let _ = std::fs::remove_file(&secret);
    fixture.sandbox.stop().await;
}

#[tokio::test]
async fn the_agents_tree_is_read_only_in_the_guest() {
    require_kvm!();
    let fixture = Fixture::new();
    let (code, _) = fixture.run("touch .agents/probe-write").await;
    assert_ne!(code, 0, "a guest write under .agents must fail");
    assert!(!fixture.root.join(".agents/probe-write").exists());
    fixture.sandbox.stop().await;
}

#[tokio::test]
async fn a_once_read_grant_exposes_the_path_read_only() {
    require_kvm!();
    let fixture = Fixture::new();
    let outside = std::env::temp_dir().join(format!("lh-sbx-grant-{}", std::process::id()));
    std::fs::write(&outside, "granted-content").unwrap();
    let (code, _) = fixture.run(&format!("cat {}", outside.display())).await;
    assert_ne!(code, 0, "not readable before the grant");
    fixture
        .sandbox
        .grant_once_paths(std::slice::from_ref(&outside))
        .await;
    let (code, text) = fixture.run(&format!("cat {}", outside.display())).await;
    assert_eq!(code, 0);
    assert!(text.contains("granted-content"));
    let (write_code, _) = fixture
        .run(&format!("echo more >> {}", outside.display()))
        .await;
    assert_ne!(write_code, 0, "the granted path must be read-only");
    let _ = std::fs::remove_file(&outside);
    fixture.sandbox.stop().await;
}

#[tokio::test]
async fn the_guest_home_is_guest_local_and_holds_no_host_dotfiles() {
    require_kvm!();
    let fixture = Fixture::new();
    let user = fixture.sandbox.host_user().to_owned();
    let (code, text) = fixture
        .run(&format!("test -e /home/{user}/.ssh && echo present"))
        .await;
    assert!(
        !text.contains("present"),
        "the guest home must not carry host dotfiles"
    );
    let _ = code;
    fixture.sandbox.stop().await;
}

#[tokio::test]
async fn a_vm_death_leaves_the_next_call_a_fresh_guest() {
    require_kvm!();
    let fixture = Fixture::new();
    let (code, _) = fixture.run("echo first").await;
    assert_eq!(code, 0);
    let guest = fixture.sandbox.guest().await.unwrap();
    guest.kill().await.unwrap();
    fixture.sandbox.invalidate().await;
    let (code, text) = fixture.run("echo second").await;
    assert_eq!(code, 0);
    assert!(text.contains("second"));
    fixture.sandbox.stop().await;
}

#[tokio::test]
async fn guest_file_writes_land_owned_by_the_guest_user() {
    require_kvm!();
    let fixture = Fixture::new();
    let files = GuestFileAccess::new(Arc::clone(&fixture.sandbox));
    let path = fixture.root.join("tool-written.txt");
    files.write_atomic(&path, b"tool-data").await.unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"tool-data");
    let bytes = files.read_bytes(&path).await.unwrap();
    assert_eq!(bytes, b"tool-data");
    let (code, text) = fixture
        .run("cat tool-written.txt && echo more >> tool-written.txt && echo append-ok")
        .await;
    assert_eq!(
        code, 0,
        "the guest user must be able to modify a tool-written file: {text}"
    );
    assert!(text.contains("append-ok"));
    fixture.sandbox.stop().await;
}

#[tokio::test]
async fn the_seeded_git_identity_commits_in_the_workspace() {
    require_kvm!();
    let fixture = Fixture::new();
    fixture
        .set_rows(&[
            ("sandbox.git_name", "Sandbox Tester"),
            ("sandbox.git_email", "tester@example.invalid"),
        ])
        .await;
    let (code, text) = fixture
        .run(
            "git init identity-repo >/dev/null 2>&1 && cd identity-repo \
             && git commit --allow-empty -m seeded >/dev/null 2>&1 \
             && git log -1 --format='%an <%ae>'",
        )
        .await;
    assert_eq!(
        code, 0,
        "the guest user must be able to commit in the workspace: {text}"
    );
    assert!(text.contains("Sandbox Tester <tester@example.invalid>"));
    fixture.sandbox.stop().await;
}

#[tokio::test]
async fn tmp_scratch_is_tmpfs_and_discarded_with_the_vm() {
    require_kvm!();
    let fixture = Fixture::new();
    let (code, text) = fixture.run("stat -f -c %T /tmp").await;
    assert_eq!(code, 0);
    assert_eq!(text.trim(), "tmpfs");
    let (code, _) = fixture.run("touch /tmp/lh-scratch-probe").await;
    assert_eq!(code, 0);
    let guest = fixture.sandbox.guest().await.unwrap();
    guest.kill().await.unwrap();
    fixture.sandbox.invalidate().await;
    let (_, text) = fixture
        .run("test -e /tmp/lh-scratch-probe && echo survived")
        .await;
    assert!(!text.contains("survived"), "scratch must not survive the VM");
    fixture.sandbox.stop().await;
}

#[tokio::test]
async fn an_unapproved_egress_destination_is_denied_before_dispatch() {
    require_kvm!();
    let fixture = Fixture::new();
    let database = bootstrap::open_session(
        &sessions_directory(&fixture.root),
        &SessionId::new("sbxegress").unwrap(),
        TimestampMs(0),
    )
    .await
    .unwrap();
    let entries = EntryTree::new(&database);
    let call = ToolCall {
        call_id: "call-egress".into(),
        tool_name: "bash".into(),
        arguments: "{}".into(),
    };
    let call_entry = entries
        .append(
            EntryKind::ToolCall,
            &tool_call_payload(&call).unwrap(),
            TimestampMs(1),
        )
        .await
        .unwrap()
        .ordinal;
    let gate = ApprovalGate::new(
        &fixture.root,
        &database,
        bootstrap::open_project_grants(bootstrap::open_project_database(&fixture.root)),
    );
    let executor = GuestBashExecutor::new(Arc::clone(&fixture.sandbox));
    let denial = executor
        .review(&BashRequest {
            command: "curl -fsSL https://example.com/probe".to_owned(),
            working_directory: fixture.root.clone(),
            approval: gate.approver(),
            call_entry,
            now: TimestampMs(2),
        })
        .await;
    match denial {
        Some(reason) => assert!(!reason.is_empty()),
        None => panic!("expected a denied review, got approval"),
    }
    assert!(
        fixture.sandbox.cached_range().is_none(),
        "a denied command must not start the VM"
    );
    fixture.sandbox.stop().await;
}

#[tokio::test]
async fn the_vm_allowlist_denies_unlisted_hosts_and_permits_listed_ones() {
    require_kvm!();
    let fixture = Fixture::new();
    let probe = "python3 -c 'import urllib.request, sys; urllib.request.urlopen(sys.argv[1], timeout=8)'";
    let (code, _) = fixture.run(&format!("{probe} https://example.com")).await;
    assert_ne!(code, 0, "an unlisted host must not be reachable");
    let (code, _) = fixture
        .run(&format!("{probe} http://169.254.169.254/latest/meta-data/"))
        .await;
    assert_ne!(code, 0, "the metadata route must be denied");
    fixture.set_rows(&[("sandbox.egress", "example.com")]).await;
    let (code, text) = fixture.run(&format!("{probe} https://example.com")).await;
    assert_eq!(code, 0, "a listed host must be reachable: {text}");
    let (code, _) = fixture
        .run(&format!("{probe} http://169.254.169.254/latest/meta-data/"))
        .await;
    assert_ne!(code, 0, "the metadata route stays denied with an allowlist");
    fixture.sandbox.stop().await;
}

#[tokio::test]
async fn yolo_opens_the_guest_network_to_unlisted_hosts() {
    require_kvm!();
    let fixture = Fixture::new();
    let probe = "python3 -c 'import urllib.request, sys; urllib.request.urlopen(sys.argv[1], timeout=8)'";
    let (code, _) = fixture.run(&format!("{probe} https://example.com")).await;
    assert_ne!(code, 0, "an unlisted host must not be reachable before yolo");
    fixture.set_rows(&[("approval.mode", "yolo")]).await;
    assert!(fixture.sandbox.access_range().await.open_network);
    let (code, text) = fixture.run(&format!("{probe} https://example.com")).await;
    assert_eq!(code, 0, "yolo must reach an unlisted host: {text}");
    let (code, _) = fixture
        .run(&format!("{probe} http://169.254.169.254/latest/meta-data/"))
        .await;
    assert_ne!(code, 0, "the metadata route stays absent in yolo");
    fixture.sandbox.stop().await;
}

#[tokio::test]
async fn no_host_credential_reaches_the_guest() {
    require_kvm!();
    let fixture = Fixture::new();
    let marker = "lh-sbx-credential-probe-value";
    unsafe { std::env::set_var("LH_SBX_CREDENTIAL_PROBE", marker) };
    let (code, text) = fixture.run("env").await;
    assert_eq!(code, 0);
    assert!(
        !text.contains(marker),
        "the harness environment must not enter the guest"
    );
    let (_, text) = fixture
        .run(
            "for p in .ssh .npmrc .netrc .aws .config/gcloud .git-credentials; do \
             test -e \"$HOME/$p\" && echo \"present:$p\"; done; true",
        )
        .await;
    assert!(
        !text.contains("present:"),
        "credential files must be absent from the guest home: {text}"
    );
    unsafe { std::env::remove_var("LH_SBX_CREDENTIAL_PROBE") };
    fixture.sandbox.stop().await;
}

#[tokio::test]
async fn a_background_command_runs_in_the_guest_and_completes() {
    require_kvm!();
    let fixture = Fixture::new();
    let executor = GuestBashExecutor::new(Arc::clone(&fixture.sandbox));
    let request = OwnedBashRequest {
        command: "echo guest-bg; touch guest-bg-marker".to_owned(),
        working_directory: fixture.root.clone(),
        timeout: Some(Duration::from_secs(30)),
        interrupt: Arc::new(AtomicBool::new(false)),
        spool_path: fixture.root.join("bg-spool.log"),
        limits: DEFAULT_OUTPUT_LIMITS,
        environment: CommandEnvironment::Inherited,
        progress: Arc::new(|_| {}),
        spool: None,
    };
    match executor.spawn(request).await {
        CommandStart::Running { completion, .. } => {
            let run = completion.await.unwrap();
            assert!(matches!(run.exit, RawExit::Exited { code: 0 }), "got {:?}", run.exit);
            assert!(String::from_utf8_lossy(run.tail.window()).contains("guest-bg"));
        }
        CommandStart::Failed(run) => panic!("background spawn failed: {:?}", run.exit),
    }
    let (code, _) = fixture.run("test -e guest-bg-marker && echo yes").await;
    assert_eq!(code, 0, "the background command's guest effect lands");
    fixture.sandbox.stop().await;
}

#[tokio::test]
async fn a_vm_death_leaves_a_running_background_command_unknown() {
    require_kvm!();
    let fixture = Fixture::new();
    let executor = GuestBashExecutor::new(Arc::clone(&fixture.sandbox));
    let request = OwnedBashRequest {
        command: "sleep 30".to_owned(),
        working_directory: fixture.root.clone(),
        timeout: None,
        interrupt: Arc::new(AtomicBool::new(false)),
        spool_path: fixture.root.join("bg-death-spool.log"),
        limits: DEFAULT_OUTPUT_LIMITS,
        environment: CommandEnvironment::Inherited,
        progress: Arc::new(|_| {}),
        spool: None,
    };
    let completion = match executor.spawn(request).await {
        CommandStart::Running { completion, .. } => completion,
        CommandStart::Failed(run) => panic!("background spawn failed: {:?}", run.exit),
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    fixture.sandbox.stop().await;
    let run = completion.await.unwrap();
    assert!(matches!(run.exit, RawExit::Unobserved), "a VM death is unknown, got {:?}", run.exit);
}
/// A child session shares the parent's guest: one VM per session. A general
/// child writes into the guest home through its own approved bash call; the
/// file must appear in the shared guest, never on the host.
#[tokio::test]
async fn a_child_runs_in_the_parents_guest() {
    if !kvm_available() {
        eprintln!("skipping: /dev/kvm unavailable");
        return;
    }
    let fixture = Fixture::new();
    fixture
        .set_rows(&[
            ("subagents.default_model", "acme/m1"),
            ("subagents.general.enabled", "true"),
        ])
        .await;

    let calls = Arc::new(AtomicU64::new(0));
    let counter = Arc::clone(&calls);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let shutdown = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&shutdown);
    let acceptor = std::thread::spawn(move || {
        while !flag.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    use std::io::{Read, Write};
                    let mut buffer = Vec::new();
                    let mut chunk = [0u8; 4096];
                    let header_end = loop {
                        match stream.read(&mut chunk) {
                            Ok(0) => break None,
                            Ok(n) => {
                                buffer.extend_from_slice(&chunk[..n]);
                                if let Some(position) =
                                    buffer.windows(4).position(|window| window == b"\r\n\r\n")
                                {
                                    break Some(position);
                                }
                            }
                            Err(_) => break None,
                        }
                    };
                    let Some(header_end) = header_end else { continue };
                    let headers = String::from_utf8_lossy(&buffer[..header_end]).to_string();
                    let content_length: usize = headers
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse().ok())?
                        })
                        .unwrap_or(0);
                    let mut body = buffer[header_end + 4..].to_vec();
                    while body.len() < content_length {
                        match stream.read(&mut chunk) {
                            Ok(0) => break,
                            Ok(n) => body.extend_from_slice(&chunk[..n]),
                            Err(_) => break,
                        }
                    }
                    let path = headers
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("");
                    let response_body = if path.ends_with("/models") {
                        r#"{"data":[{"id":"m1","context_length":8192}]}"#.to_owned()
                    } else if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                        r#"{"choices":[{"message":{"content":null,"tool_calls":[{"id":"call_1","type":"function","function":{"name":"bash","arguments":"{\"command\":\"echo child > $HOME/child-probe.txt\"}"}}]}}]}"#.to_owned()
                    } else {
                        r#"{"choices":[{"message":{"content":"done"}}]}"#.to_owned()
                    };
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        response_body.len()
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(response_body.as_bytes());
                    let _ = stream.flush();
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });

    let base_url = format!("http://127.0.0.1:{port}");
    let declaration = lh_core::testing::provider::ProviderDeclaration {
        id: "acme".to_owned(),
        base_url: base_url.clone(),
        format: "chat-completions".to_owned(),
        catalog_url: Some(format!("{base_url}/models")),
        catalog_reader: Some("openai-list".to_owned()),
        auth: lh_core::testing::provider::AuthEntry::api_key(),
        extra_headers: Vec::new(),
        models: Vec::new(),
    };
    let config_home = fixture.root.parent().unwrap().join("child-home");
    std::fs::create_dir_all(&config_home).unwrap();
    let credentials =
        bootstrap::open_credential_store(bootstrap::open_auth_database(&config_home));
    credentials
        .put(
            "acme",
            "api-key",
            &lh_core::testing::provider::Credential::ApiKey {
                api_key: lh_core::testing::provider::Secret::new("sk-test"),
            },
            TimestampMs(0),
        )
        .await
        .unwrap();
    let user = bootstrap::open_user_database(&config_home);
    let empty = lh_core::testing::extensions::LoadedExtensions {
        extensions: Vec::new(),
        errors: Vec::new(),
    };
    let fetcher = bootstrap::build_catalog_fetcher(&user, &empty);
    fetcher.fetch(&declaration, Vec::new(), TimestampMs(0)).await.unwrap();
    let (providers, _) = lh_core::testing::provider::ProviderSet::new(vec![declaration]);
    let factory = bootstrap::build_provider_factory(
        providers.clone(),
        credentials,
        fetcher,
        bootstrap::build_openai_login(bootstrap::open_credential_store(
            bootstrap::open_auth_database(&config_home),
        )),
    );

    let parent_id = SessionId::new("sbx-parent").unwrap();
    let database = bootstrap::open_session(&sessions_directory(&fixture.root), &parent_id, TimestampMs(0))
        .await
        .unwrap();
    let assembly = lh_core::testing::session::children::ChildAssembly {
        workspace_root: fixture.root.clone(),
        parent_id: parent_id.clone(),
        parent_database: database.clone(),
        configuration: fixture.configuration.clone(),
        provider_factory: factory.clone(),
        catalog: bootstrap::open_catalog_store(&user),
        reviewer: Arc::new(AllowAll),
        answerer: Arc::new(ApproveAll),
        project_grants: bootstrap::open_project_grants(bootstrap::open_project_database(&fixture.root)),
        extensions: Vec::new(),
        events: Arc::new(lh_core::NullEventSink),
        thinking: 0.0,
        opener: {
            let sessions = sessions_directory(&fixture.root);
            Arc::new(move |id, now| {
                let sessions = sessions.clone();
                Box::pin(async move { bootstrap::open_session(&sessions, &id, now).await })
            })
        },
        parent_gate: Arc::new(lh_core::testing::tools::ApprovalGate::new(
            &fixture.root,
            &database,
            bootstrap::open_project_grants(bootstrap::open_project_database(&fixture.root)),
        )),
        sandbox: Arc::clone(&fixture.sandbox),
    };
    let registry = lh_core::testing::session::children::ChildRegistry::new(
        &database,
        assembly,
        Arc::new(lh_core::testing::session::children::ChildSlots::new()),
    );
    let call_entry = EntryTree::new(&database)
        .append(EntryKind::UserMessage, "\"delegate\"", TimestampMs(0))
        .await
        .unwrap()
        .ordinal;
    let outcome = lh_core::testing::agents::ChildSpawner::spawn(
        &registry,
        lh_core::testing::agents::ChildSpawnRequest {
            backend: "lh".to_owned(),
            agent: "general".to_owned(),
            task: "write the probe".to_owned(),
            label: "guest probe".to_owned(),
            model: Some(lh_core::testing::provider::ModelReference::parse("acme/m1").unwrap()),
            background: false,
            notify_parent: true,
            child_id: None,
            call_entry,
            now: TimestampMs(1),
        },
    )
    .await
    .unwrap();
    let lh_core::testing::agents::ChildSpawnOutcome::Completed(result) = outcome else {
        panic!("the child must complete: {outcome:?}");
    };
    assert_eq!(result.status, lh_core::TaskState::Completed, "report: {}", result.report);

    let host_home = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".to_owned()));
    assert!(!host_home.join("child-probe.txt").exists(), "the write must stay in the guest");
    let (code, output) = fixture.run("cat $HOME/child-probe.txt").await;
    assert_eq!(code, 0);
    assert_eq!(output.trim(), "child", "the child shares the parent's guest home");

    shutdown.store(true, Ordering::SeqCst);
    let _ = acceptor.join();
    fixture.sandbox.stop().await;
}

struct AllowAll;

#[async_trait::async_trait]
impl lh_core::testing::tools::Reviewer for AllowAll {
    async fn review(
        &self,
        _request: &lh_core::testing::tools::ReviewRequest<'_>,
    ) -> Result<lh_core::testing::tools::Verdict, lh_core::testing::tools::ReviewError> {
        Ok(lh_core::testing::tools::Verdict::allow("sandbox test reviewer"))
    }
}

struct ApproveAll;

#[async_trait::async_trait]
impl lh_core::testing::tools::Answerer for ApproveAll {
    async fn decide(
        &self,
        _prompt: &lh_core::testing::tools::ApprovalPrompt<'_>,
    ) -> Result<lh_core::testing::tools::Answer, lh_core::testing::tools::AnswerError> {
        Ok(lh_core::testing::tools::Answer::Once)
    }
}
