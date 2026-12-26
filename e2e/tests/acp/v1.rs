use std::{fs, path::Path};

use lh_e2e::acp_client::AcpClient;
use lh_e2e::fixtures::{TestFixture, execute_statements, query_count};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

fn build_v1_mock_server() -> MockLlmServer {
    MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "p1".to_owned(),
                name: "plan".to_owned(),
                args: json!({
                    "entries": [{"content": "Ask then write", "priority": "high", "status": "in_progress"}]
                }),
            },
            MockTurnReply::ToolCall {
                call_id: "a1".to_owned(),
                name: "ask".to_owned(),
                args: json!({
                    "questions": [
                        {
                            "question": "Which color?",
                            "options": [
                                { "label": "blue", "description": "Use the existing blue path." },
                                { "label": "red", "description": "Switch to the red path." }
                            ]
                        },
                        {
                            "question": "Which checks?",
                            "options": [
                                { "label": "lint", "description": "Run static checks." },
                                { "label": "tests", "description": "Run executable checks." }
                            ],
                            "allow_multiple": true,
                            "allow_freeform": false
                        }
                    ]
                }),
            },
            MockTurnReply::ToolCall {
                call_id: "w1".to_owned(),
                name: "write".to_owned(),
                args: json!({ "path": "v1.txt", "content": "blue\n" }),
            },
            MockTurnReply::ToolCall {
                call_id: "w-deny".to_owned(),
                name: "write".to_owned(),
                args: json!({ "path": "v1-denied.txt", "content": "nope\n" }),
            },
            MockTurnReply::Text {
                text: "Done in v1.".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::ToolCall {
                call_id: "b1".to_owned(),
                name: "bash".to_owned(),
                args: json!({ "command": lh_e2e::shell_create_file_command("flag") }),
            },
            MockTurnReply::ToolCall {
                call_id: "b2".to_owned(),
                name: "bash".to_owned(),
                args: json!({ "command": lh_e2e::shell_create_file_command("flag") }),
            },
            MockTurnReply::Text {
                text: "Used project grant.".to_owned(),
                delay_ms: 0,
            },
        ],
        "REVIEW\nneeds user decision",
    )
}

fn handle_v1_elicitation(params: &Value) -> Value {
    assert_eq!(params["message"], "Answer these questions.");
    let schema = &params["requestedSchema"];
    assert_eq!(schema["type"], "object");
    let properties = schema["properties"].as_object().unwrap();
    assert_eq!(properties["question_1"]["type"], "string");
    assert_eq!(properties["question_1_other"]["type"], "string");
    assert_eq!(properties["question_2"]["type"], "array");
    assert_eq!(properties["question_2"]["minItems"], 1);
    assert!(properties.get("question_2_other").is_none());
    json!({
        "action": "accept",
        "content": {
            "question_1": "blue",
            "question_1_other": "a dark one",
            "question_2": ["lint", "lint", "a choice nobody offered"],
            "question_2_note": "run lint first"
        }
    })
}

async fn init_v1_session_and_check_commands(client: &mut AcpClient, root: &Path) -> String {
    let init = client
        .call(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {
                    "auth": { "terminal": true },
                    "elicitation": { "form": {} },
                    "session": { "notices": {}, "compaction": {} }
                }
            }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(init["result"]["protocolVersion"], 1);
    assert_eq!(init["result"]["agentCapabilities"]["loadSession"], true);
    assert_eq!(
        init["result"]["agentCapabilities"]["mcpCapabilities"]["http"],
        false
    );
    assert_eq!(
        init["result"]["agentCapabilities"]["mcpCapabilities"]["sse"],
        false
    );
    assert_eq!(init["result"]["authMethods"][0]["id"], "login");
    assert_eq!(init["result"]["authMethods"][0]["args"], json!(["--login"]));

    let created = client
        .call(
            "session/new",
            json!({
                "cwd": root,
                "mcpServers": [{"name": "ignored", "command": "false", "args": [], "env": []}]
            }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    assert_eq!(created["result"]["modes"]["currentModeId"], "manual");

    let advertised = client
        .wait_for_update(
            |u| u["params"]["update"]["sessionUpdate"] == "available_commands_update",
            |_, _| json!({}),
        )
        .await;
    let advertised_names: Vec<&str> = advertised["params"]["update"]["availableCommands"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|cmd| cmd["name"].as_str())
        .collect();
    for expected in ["session", "reload", "skills", "config", "export"] {
        assert!(
            advertised_names.contains(&expected),
            "missing {expected}: {advertised_names:?}"
        );
    }
    for excluded in ["setup", "login", "resume", "new", "model", "effort"] {
        assert!(
            !advertised_names.contains(&excluded),
            "unexpected {excluded}: {advertised_names:?}"
        );
    }
    session_id
}

async fn verify_v1_prompt_permissions_and_elicitation(
    client: &mut AcpClient,
    server: &MockLlmServer,
    fixture: &TestFixture,
    session_id: &str,
) {
    let mut saw_perm_options = Vec::new();
    let mut saw_perm_shapes = Vec::new();
    let mut saw_elicitation = false;
    let prompt_resp = client
        .call(
            "session/prompt",
            json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "Run v1 flow" }] }),
            |method, params| match method {
                "elicitation/create" => {
                    saw_elicitation = true;
                    handle_v1_elicitation(params)
                }
                "session/request_permission" => {
                    saw_perm_options = params["options"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|o| o["optionId"].as_str().unwrap().to_owned())
                        .collect();
                    let raw = params["toolCall"]["rawInput"]["resource"]
                        .as_str()
                        .unwrap_or("");
                    saw_perm_shapes.push((
                        raw.to_owned(),
                        params["toolCall"]["kind"].as_str().unwrap_or("").to_owned(),
                        params["toolCall"]["locations"].as_array().map_or_default(|locs| {
                            locs.iter()
                                .filter_map(|l| l["path"].as_str().map(str::to_owned))
                                .collect::<Vec<_>>()
                        }),
                    ));
                    if raw.contains("v1-denied") {
                        json!({ "outcome": { "outcome": "selected", "optionId": "reject_once" } })
                    } else {
                        json!({ "outcome": { "outcome": "selected", "optionId": "allow_once" } })
                    }
                }
                _ => json!({}),
            },
        )
        .await;
    assert_eq!(prompt_resp["result"]["stopReason"], "end_turn");
    assert!(saw_elicitation);
    let answer_output = lh_e2e::mock_llm::tool_output(server, "a1");
    assert!(answer_output.contains("Q: Which color?\nA:\n- blue\n- a dark one"));
    assert!(answer_output.contains("Q: Which checks?\nA: lint"));
    assert!(answer_output.contains("Note: run lint first"));
    let write_shape = saw_perm_shapes
        .iter()
        .find(|(res, _, _)| res.contains("v1.txt"))
        .unwrap();
    assert_eq!(write_shape.1, "edit");
    assert!(
        write_shape
            .2
            .iter()
            .any(|p| p.ends_with("v1.txt") && Path::new(p).is_absolute())
    );
    assert_eq!(saw_perm_options, ["allow_once", "reject_once"]);
    assert_eq!(
        fs::read_to_string(fixture.root.join("v1.txt")).unwrap(),
        "blue\n"
    );
    assert!(!fixture.root.join("v1-denied.txt").exists());
}

async fn verify_v1_modes_list_and_close(
    client: &mut AcpClient,
    fixture: &TestFixture,
    session_id: &str,
) {
    let set_mode = client
        .call(
            "session/set_mode",
            json!({ "sessionId": session_id, "modeId": "allow_edits" }),
            |_, _| json!({}),
        )
        .await;
    assert!(set_mode.get("error").is_none());
    let mut perm_count = 0usize;
    let second_resp = client
        .call(
            "session/prompt",
            json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "Run touch twice" }] }),
            |method, params| {
                if method == "session/request_permission" {
                    perm_count += 1;
                    let offered = params["options"].as_array().unwrap().iter();
                    assert_eq!(
                        offered.map(|option| &option["optionId"]).collect::<Vec<_>>(),
                        ["allow_once", "allow_session", "allow_project", "reject_once"]
                    );
                    return json!({ "outcome": { "outcome": "selected", "optionId": "allow_project" } });
                }
                json!({})
            },
        )
        .await;
    assert_eq!(second_resp["result"]["stopReason"], "end_turn");
    assert_eq!(perm_count, 1);
    assert!(client.notifications.iter().any(|u| {
        u["params"]["update"]["sessionUpdate"] == "current_mode_update"
            && u["params"]["update"]["currentModeId"] == "allow_edits"
    }));
    assert!(fixture.root.join("flag").exists());

    let listed = client
        .call("session/list", json!({ "cwd": fixture.root }), |_, _| {
            json!({})
        })
        .await;
    assert!(
        listed["result"]["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["sessionId"] == session_id)
    );
    let occupied = client
        .call(
            "session/load",
            json!({ "sessionId": session_id, "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    assert!(occupied.get("error").is_some());

    client.close_session(session_id).await;
    client.close_stdin();
    let _ = client.child.wait().await;
    assert!(
        query_count(
            &fixture.project_config_db(),
            "SELECT COUNT(*) FROM project_grant"
        )
        .await
            > 0
    );
}

async fn verify_v1_reattach_and_child_refusal(fixture: &TestFixture, session_id: &str) {
    let mut reattached = fixture.spawn_acp().await;
    reattached.initialize_v1().await;
    let loaded = reattached
        .call(
            "session/load",
            json!({ "sessionId": session_id, "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(loaded["result"]["modes"]["currentModeId"], "manual");
    assert!(
        reattached
            .notifications
            .iter()
            .any(|u| u["params"]["update"]["sessionUpdate"] == "plan")
    );
    assert!(
        reattached
            .notifications
            .iter()
            .any(|u| u["params"]["update"]["sessionUpdate"] == "agent_message_chunk")
    );

    let child_id = "acp-child-1";
    let dir = fixture.sessions_dir();
    let dir_clone = dir.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            drop(
                lh_core::bootstrap::open_session(
                    &dir_clone,
                    &lh_core::api::storage::SessionId::new(child_id).unwrap(),
                    lh_core::api::storage::TimestampMs(1),
                )
                .await
                .unwrap(),
            );
        });
    })
    .join()
    .unwrap();
    execute_statements(
        &dir.join(format!("{child_id}.db")),
        &[&format!(
            "UPDATE session_metadata SET parent_session_id = '{session_id}'"
        )],
    )
    .await;
    let child_refused = reattached
        .call(
            "session/load",
            json!({ "sessionId": child_id, "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    assert!(child_refused.get("error").is_some());
    let _ = reattached.child.kill().await;
}

#[tokio::test]
async fn acp_v1_lifecycle_permissions_elicitation_modes_plan_and_load_replay() {
    let fixture = TestFixture::new("v1");
    fixture.suppress_official_extensions();
    let server = build_v1_mock_server();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = fixture.spawn_acp().await;
    let session_id = init_v1_session_and_check_commands(&mut client, &fixture.root).await;
    verify_v1_prompt_permissions_and_elicitation(&mut client, &server, &fixture, &session_id).await;
    verify_v1_modes_list_and_close(&mut client, &fixture, &session_id).await;
    verify_v1_reattach_and_child_refusal(&fixture, &session_id).await;
}
