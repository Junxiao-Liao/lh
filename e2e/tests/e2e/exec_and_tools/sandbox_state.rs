use std::{fs, process::Stdio, time::Duration};

use lh_core::api::config::WriteScope;
use lh_e2e::{
    fixtures::{TestFixture, execute_statements},
    mock_llm::{MockLlmServer, MockTurnReply, tool_output},
};
use serde_json::json;

const SMALL_IMAGE: &str = "debian:bookworm-slim";

fn home_directory_workspace(tag: &str) -> TestFixture {
    let short_enough_for_unix_sockets =
        std::env::temp_dir().join(format!("lh-{tag}-{}", std::process::id()));
    let home = short_enough_for_unix_sockets.join("home");
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("AGENTS.md"), "# home\n").unwrap();
    TestFixture {
        base: short_enough_for_unix_sockets,
        root: home.clone(),
        home,
    }
}

fn bash(call_id: &str, command: &str) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: "bash".to_owned(),
        args: json!({ "command": command, "description": "look at lh data" }),
    }
}

fn done() -> MockTurnReply {
    MockTurnReply::Text {
        text: "done".to_owned(),
        delay_ms: 0,
    }
}

async fn use_small_image(fixture: &TestFixture) {
    execute_statements(
        &fixture.global_config_db(),
        &[&format!(
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('sandbox.image', '{SMALL_IMAGE}', 1)"
        )],
    )
    .await;
}

#[tokio::test]
async fn the_sandbox_refuses_to_start_inside_the_data_of_lh() {
    let fixture = TestFixture::new("sandbox-inside-state");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(vec![bash("inside-state", "pwd"), done()], "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let cache_dir = fixture.base.display().to_string();
    let output = fixture.run_exec_raw(
        &["--json", "--allow-mutations", "where am I"],
        None,
        &[("LH_CACHE_DIR", &cache_dir)],
    );

    assert!(output.status.success(), "{output:?}");
    let refusal = tool_output(&server, "inside-state");
    assert!(
        refusal.contains(&format!(
            "the sandbox cannot start in {}",
            fixture.root.display()
        )),
        "{refusal}"
    );
}

#[tokio::test]
async fn commands_in_the_sandbox_cannot_see_the_data_of_lh_in_a_home_directory_workspace() {
    let fixture = home_directory_workspace("a");
    fixture.suppress_official_extensions();
    let roots = fixture.roots();
    let data = roots.data_dir().display().to_string();
    let config = roots.config_dir().display().to_string();
    let cache = roots.cache_dir().display().to_string();
    let command = format!(
        "echo workspace > from-guest.txt; \
         for dir in '{data}' '{config}' '{cache}'; do echo \"entries $(ls -A \"$dir\" | wc -l)\"; done; \
         cat '{data}/global/config.db' > /dev/null 2>&1 && echo leaked; \
         echo x > '{data}/planted' && echo planted; \
         umount '{data}' 2>/dev/null && echo unmounted; \
         echo finished"
    );
    let server = MockLlmServer::start(vec![bash("look", &command), done()], "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    use_small_image(&fixture).await;

    fixture.run_exec(&["--json", "--allow-mutations", "look around"]);

    let seen = tool_output(&server, "look");
    assert!(seen.contains("finished"), "{seen}");
    assert_eq!(seen.matches("entries 0").count(), 3, "{seen}");
    for leak in ["leaked", "planted", "unmounted"] {
        assert!(!seen.lines().any(|line| line == leak), "{leak}: {seen}");
    }
    assert_eq!(
        fs::read_to_string(fixture.home.join("from-guest.txt")).unwrap(),
        "workspace\n",
        "the rest of the workspace stays writable"
    );
    assert!(!roots.data_dir().join("planted").exists());
}

#[tokio::test]
async fn pruning_caches_keeps_the_runtime_of_a_running_guest() {
    let fixture = home_directory_workspace("b");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![bash("first", "echo first-command"), MockTurnReply::Hold],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    use_small_image(&fixture).await;

    let mut running = fixture
        .command(&["exec", "--json", "--allow-mutations", "keep a guest open"])
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let turn_review_and_next_turn = 3;
    server
        .wait_for_requests_async(turn_review_and_next_turn, Duration::from_secs(120))
        .await;
    assert!(tool_output(&server, "first").contains("first-command"));

    let pruned = fixture.run_lh(&["storage", "prune", "--caches"]);
    let report = String::from_utf8_lossy(&pruned.stdout).into_owned();
    assert!(report.contains("sandbox kept"), "{report}");
    assert!(!report.contains("caches"), "{report}");

    server.release_holds();
    assert!(running.wait().unwrap().success());
    let pruned = fixture.run_lh(&["storage", "prune", "--caches"]);
    let report = String::from_utf8_lossy(&pruned.stdout).into_owned();
    assert!(!report.contains("sandbox kept"), "{report}");
    assert!(report.contains("caches "), "{report}");
}

#[tokio::test]
async fn a_new_host_leaves_running_commands_in_the_previous_guest() {
    let fixture = home_directory_workspace("c");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "ticks".to_owned(),
                name: "bash".to_owned(),
                args: json!({
                    "command": "for tick in $(seq 300); do echo $tick >> ticks.txt; sleep 0.2; done",
                    "disposition": "background",
                    "description": "ticks",
                }),
            },
            bash(
                "new-host",
                "echo https://example.com; before=$(wc -l < ticks.txt); sleep 6; \
                 [ $(wc -l < ticks.txt) -gt $before ] && echo still-ticking",
            ),
            bash("failure", "false"),
            done(),
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    use_small_image(&fixture).await;

    fixture.run_exec(&["--json", "--allow-mutations", "allow one more host"]);

    let seen = tool_output(&server, "new-host");
    assert!(seen.contains("[New sandbox:"), "{seen}");
    assert!(seen.contains("go on in the previous one"), "{seen}");
    assert!(seen.contains("still-ticking"), "{seen}");
    let failure = tool_output(&server, "failure");
    assert!(!failure.contains("[New sandbox:"), "{failure}");
    assert!(failure.contains("only reaches example.com"), "{failure}");
}

#[tokio::test]
async fn a_command_sees_a_file_that_was_written_a_moment_ago() {
    let fixture = home_directory_workspace("e");
    fixture.suppress_official_extensions();
    fs::write(fixture.root.join("note.txt"), "the old text\n").unwrap();
    let look = |call_id: &str| bash(call_id, "cat note.txt; ls new.txt");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "read".to_owned(),
                name: "read".to_owned(),
                args: json!({"path": "note.txt"}),
            },
            look("before"),
            MockTurnReply::ToolCall {
                call_id: "write".to_owned(),
                name: "write".to_owned(),
                args: json!({"path": "note.txt", "content": "a new and longer text\n"}),
            },
            MockTurnReply::ToolCall {
                call_id: "create".to_owned(),
                name: "write".to_owned(),
                args: json!({"path": "new.txt", "content": "new\n"}),
            },
            look("after"),
            done(),
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    use_small_image(&fixture).await;

    fixture.run_exec(&["--json", "--allow-mutations", "change the note"]);

    let before = tool_output(&server, "before");
    assert!(before.contains("the old text"), "{before}");
    let after = tool_output(&server, "after");
    assert!(after.contains("a new and longer text"), "{after}");
    assert!(after.contains(": exit 0"), "{after}");
}

#[tokio::test]
async fn a_cancelled_turn_keeps_the_guest() {
    let fixture = home_directory_workspace("d");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            bash(
                "cancelled",
                "echo kept > /tmp/kept; touch started; sleep 60",
            ),
            bash(
                "later",
                "cat /tmp/kept; grep -l sleep /proc/[0-9]*/comm || echo nothing-sleeps",
            ),
            done(),
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    fixture
        .configure_scoped_async("approval.mode", "yolo", WriteScope::Project)
        .await;
    use_small_image(&fixture).await;

    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    let prompt = |text: &str| json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": text }] });
    let first = client.begin_call("session/prompt", prompt("start")).await;
    let started = fixture.root.join("started");
    for _ in 0..1200 {
        if started.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(started.exists(), "the command never ran in the guest");
    client
        .notify("session/cancel", json!({ "sessionId": session_id }))
        .await;
    let cancelled = client
        .wait_response(first, Duration::from_secs(10), |_, _| json!({}))
        .await;
    assert_eq!(cancelled["result"]["stopReason"], "cancelled");

    let second = client.begin_call("session/prompt", prompt("go on")).await;
    client
        .wait_response(second, Duration::from_secs(60), |_, _| json!({}))
        .await;
    let seen = tool_output(&server, "later");
    assert!(seen.contains("kept\nnothing-sleeps"), "{seen}");
    assert!(!seen.contains("[New sandbox:"), "{seen}");
    client.close_session(&session_id).await;
    let _ = client.child.kill().await;
}
