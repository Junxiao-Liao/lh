use std::fs;

use lh_e2e::{
    fixtures::{TestFixture, execute_statements},
    mock_llm::{MockLlmServer, MockTurnReply, tool_output},
};
use serde_json::json;

const SMALL_IMAGE: &str = "debian:bookworm-slim";

fn home_directory_workspace() -> TestFixture {
    let short_enough_for_unix_sockets =
        std::env::temp_dir().join(format!("lh-{}", std::process::id()));
    let home = short_enough_for_unix_sockets.join("home");
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("AGENTS.md"), "# home\n").unwrap();
    TestFixture {
        base: short_enough_for_unix_sockets,
        root: home.clone(),
        home,
    }
}

fn bash_then_done(call_id: &str, command: &str) -> MockLlmServer {
    MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: call_id.to_owned(),
                name: "bash".to_owned(),
                args: json!({ "command": command, "description": "look at lh data" }),
            },
            MockTurnReply::Text {
                text: "done".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    )
}

#[tokio::test]
async fn the_sandbox_refuses_to_start_inside_the_data_of_lh() {
    let fixture = TestFixture::new("sandbox-inside-state");
    fixture.suppress_official_extensions();
    let server = bash_then_done("inside-state", "pwd");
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
    let fixture = home_directory_workspace();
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
    let server = bash_then_done("look", &command);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    execute_statements(
        &fixture.global_config_db(),
        &[&format!(
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('sandbox.image', '{SMALL_IMAGE}', 1)"
        )],
    )
    .await;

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
