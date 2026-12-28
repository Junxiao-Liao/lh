use std::sync::atomic::{AtomicUsize, Ordering};

use lh_e2e::fixtures::{MockWebBackendServer, TestFixture, WebReply};
use serde_json::{Value, json};

use super::{config_options_json, find_config_option, select_values};

#[tokio::test]
async fn acp_announces_every_built_in_provider_and_where_its_key_may_go() {
    let fixture = TestFixture::new("announced-providers");
    fixture.suppress_official_extensions();
    let mut client = fixture.spawn_acp().await;
    let init = client.initialize_v1().await;
    let _ = client.child.kill().await;

    let announced = init["result"]["agentCapabilities"]["_meta"]["acpc/providers"]
        .as_array()
        .unwrap();
    assert!(announced.len() > 30, "{}", announced.len());
    let of = |id: &str| announced.iter().find(|it| it["id"] == id).unwrap();
    assert_eq!(
        of("deepseek"),
        &json!({
            "id": "deepseek",
            "name": "DeepSeek",
            "variable": "DEEPSEEK_API_KEY",
            "origins": ["https://api.deepseek.com"],
            "modelsStartWith": "deepseek/",
            "keyPage": "https://platform.deepseek.com/api_keys",
            "keyCheck": {
                "address": "https://api.deepseek.com/models",
                "headers": { "authorization": "Bearer {key}" },
            },
        })
    );
    assert_eq!(
        of("minimax")["keyCheck"]["headers"],
        json!({ "x-api-key": "{key}", "anthropic-version": "2023-06-01" })
    );
    assert_eq!(
        of("openrouter")["keyCheck"]["address"],
        "https://openrouter.ai/api/v1/key"
    );
    let mut variables: Vec<_> = announced.iter().map(|it| it["variable"].as_str()).collect();
    variables.sort_unstable();
    variables.dedup();
    assert_eq!(variables.len(), announced.len());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_live_model_list_is_completed_by_known_facts_and_nothing_more() {
    let fixture = TestFixture::new("declared-facts");
    fixture.suppress_official_extensions();
    std::fs::write(fixture.root.join("note.txt"), "alpha line\n").unwrap();
    let turns = AtomicUsize::new(0);
    let server = MockWebBackendServer::start(move |request| {
        if request.path == "/models" {
            return WebReply::json(200, &json!([{ "id": "listed" }]));
        }
        let message = match turns.fetch_add(1, Ordering::SeqCst) {
            0 => {
                json!({ "content": null, "tool_calls": [{ "id": "read-1", "type": "function", "function": { "name": "read", "arguments": "{\"path\":\"note.txt\"}" } }] })
            }
            _ => json!({ "content": "READ_IT" }),
        };
        WebReply::json(
            200,
            &json!({ "choices": [{ "message": message, "finish_reason": "stop" }] }),
        )
    });
    let source = fixture.write_extension(
        "declared-ext",
        &format!(
            "name = \"declared\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n\n[provider]\nid = \"mock\"\nbase_url = \"{0}\"\nformat = \"chat-completions\"\ncatalog_url = \"{0}/models\"\nexpects_reasoning_text = true\n[provider.auth]\nkind = \"none\"\n[[provider.model_facts]]\nid = \"listed\"\ncontext_window = 1000000\nthinking_levels = [\"low\", \"max\"]\nthinking_style = \"effort\"\n[[provider.model_facts]]\nid = \"retired\"\n",
            server.base_url()
        ),
        "",
    );
    fixture.install_extension(&source, Some("declared"));
    fixture.configure_model("mock/listed").await;

    let answer = tokio::task::block_in_place(|| fixture.run_exec(&["--json", "Read note.txt"]));
    let answer: Value = serde_json::from_slice(&answer.stdout).unwrap();
    assert_eq!(answer["final_text"], "READ_IT");
    let sent = server.requests_to("POST", "/chat/completions");
    let messages = sent[1].json()["messages"].clone();
    let call = messages
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message.get("tool_calls").is_some())
        .unwrap()
        .clone();
    assert_eq!(call["reasoning_content"], "", "{call}");

    let mut client = fixture.spawn_acp().await;
    client.initialize_v2().await;
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let _ = client.child.kill().await;
    let options = config_options_json(&created);
    let models = select_values(find_config_option(&options, "model").unwrap());
    assert_eq!(models, ["mock/listed"]);
    let levels = select_values(find_config_option(&options, "thought_level").unwrap());
    assert!(levels.contains(&"max".to_owned()), "{levels:?}");
}
