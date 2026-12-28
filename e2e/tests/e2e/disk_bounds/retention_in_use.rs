use lh_e2e::failure_details::ShownChild;
use std::{
    collections::BTreeSet,
    fs,
    process::{Child, Stdio},
    time::{Duration, Instant},
};

use lh_e2e::{
    fixtures::{TestFixture, days_ago_ms},
    mock_llm::{MockLlmServer, MockTurnReply},
};
use serde_json::{Value, json};

const DEADLINE: Duration = Duration::from_secs(30);

fn wait_until(what: &str, mut reached: impl FnMut() -> bool) {
    let started = Instant::now();
    while !reached() {
        assert!(started.elapsed() < DEADLINE, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn workspace_metadata(fixture: &TestFixture) -> Value {
    let path = fixture.project_paths().root().join("workspace.json");
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn forget_last_cleanup(fixture: &TestFixture) {
    let path = fixture.project_paths().root().join("workspace.json");
    let mut metadata = workspace_metadata(fixture);
    metadata["last_gc_ms"] = Value::Null;
    fs::write(path, serde_json::to_vec_pretty(&metadata).unwrap()).unwrap();
}

async fn project_with_expired_sessions(
    tag: &str,
    server: &MockLlmServer,
    others: i64,
) -> (TestFixture, String) {
    let fixture = TestFixture::new(tag);
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    fixture
        .configure_key_async("storage.max_session_age_days", "90")
        .await;
    fixture.run_exec(&["--json", "remember the blue door"]);
    let wanted = fixture.only_session_id();
    fixture
        .set_session_last_used(&wanted, days_ago_ms(300))
        .await;
    for index in 0..others {
        fixture
            .seed_session(&format!("s-expired-{index}"), days_ago_ms(100 + index))
            .await;
    }
    forget_last_cleanup(&fixture);
    (fixture, wanted)
}

fn spawn_quiet(fixture: &TestFixture, args: &[&str]) -> Child {
    fixture
        .command(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn text(reply: &str) -> MockTurnReply {
    MockTurnReply::Text {
        text: reply.to_owned(),
        delay_ms: 0,
    }
}

#[tokio::test]
async fn the_daily_cleanup_keeps_the_expired_session_that_exec_resumes() {
    let server = MockLlmServer::start(vec![text("noted"), MockTurnReply::Hold], "ALLOW");
    let (fixture, wanted) = project_with_expired_sessions("retention-exec", &server, 12).await;

    let answered = server.request_count();
    let resumed = spawn_quiet(
        &fixture,
        &["exec", "--json", "--session", &wanted, "which door?"],
    );
    server.wait_for_requests(answered + 1, DEADLINE);
    wait_until("the daily cleanup", || {
        !workspace_metadata(&fixture)["last_gc_ms"].is_null()
    });
    server.release_holds();
    let output = resumed.shown_wait_with_output().unwrap();

    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fixture.session_ids(),
        BTreeSet::from([wanted]),
        "the cleanup removes the other expired sessions and keeps the resumed one"
    );
    let last_request = server.captured_requests().pop().unwrap();
    assert!(
        last_request.contains("remember the blue door"),
        "the resumed turn must carry the earlier conversation"
    );
}

#[tokio::test]
async fn the_daily_cleanup_keeps_the_expired_session_that_an_editor_loads() {
    let server = MockLlmServer::start(vec![text("noted")], "ALLOW");
    let (fixture, wanted) = project_with_expired_sessions("retention-acp", &server, 12).await;

    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let loaded = client
        .call(
            "session/load",
            json!({ "sessionId": wanted, "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    assert!(loaded.get("error").is_none(), "{loaded}");
    wait_until("the daily cleanup", || {
        !workspace_metadata(&fixture)["last_gc_ms"].is_null()
    });
    assert_eq!(fixture.session_ids(), BTreeSet::from([wanted.clone()]));
    client.close_session(&wanted).await;
    let _ = client.child.kill().await;
}

#[test]
fn the_daily_cleanup_keeps_the_expired_session_that_the_terminal_app_resumes() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server = MockLlmServer::start(vec![text("noted")], "ALLOW");
    let (fixture, wanted) =
        runtime.block_on(project_with_expired_sessions("retention-tui", &server, 12));

    let mut pty = fixture.spawn_tui_with_args(&["resume", &wanted], &[], 100, 32);
    pty.read_until("remember the blue door", DEADLINE).unwrap();
    wait_until("the daily cleanup", || {
        !workspace_metadata(&fixture)["last_gc_ms"].is_null()
    });
    assert_eq!(fixture.session_ids(), BTreeSet::from([wanted]));
    pty.kill();
}

#[tokio::test]
async fn a_session_opened_while_a_prune_runs_is_never_deleted_under_it() {
    let server = MockLlmServer::start(vec![text("noted")], "ALLOW");
    let (fixture, wanted) = project_with_expired_sessions("retention-race", &server, 32).await;
    for id in fixture.session_ids() {
        let output = fixture.session_output_dir(&id);
        fs::create_dir_all(&output).unwrap();
        for index in 0..400 {
            fs::write(output.join(format!("{index}.log")), b"output").unwrap();
        }
    }
    let stored = fixture.session_ids().len();
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;

    let mut prune = spawn_quiet(&fixture, &["storage", "prune"]);
    wait_until("the first removal", || fixture.session_ids().len() < stored);
    let loaded = client
        .call(
            "session/load",
            json!({ "sessionId": wanted, "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    assert!(prune.wait().unwrap().success());

    let opened = loaded.get("error").is_none();
    assert_eq!(
        (
            fixture.session_db(&wanted).is_file(),
            fixture.session_output_dir(&wanted).is_dir(),
        ),
        (opened, opened),
        "a session is either opened and complete or refused and removed: {loaded}"
    );
    if opened {
        client.close_session(&wanted).await;
    }
    let _ = client.child.kill().await;
}
