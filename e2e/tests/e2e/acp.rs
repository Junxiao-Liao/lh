mod built_in_providers;
mod claude_messages;
#[cfg(unix)]
mod close_and_resume;
mod commands;
mod context_use;
mod interop;
mod masked_output;
mod models;
mod native_delegation;
mod outcomes;
#[cfg(unix)]
mod pictures;
#[cfg(unix)]
mod process_left_behind;
mod request_prefix;
mod steering;
mod system_prompt;
mod v1;
mod v2;
mod web_tool_kinds;

use lh_e2e::acp_client::AcpClient;
use serde_json::{Value, json};

pub(crate) fn find_config_option<'a>(options: &'a [Value], config_id: &str) -> Option<&'a Value> {
    options
        .iter()
        .find(|option| option["configId"] == config_id || option["id"] == config_id)
}

pub(crate) fn select_values(option: &Value) -> Vec<String> {
    let mut values = Vec::new();
    for entry in option["options"].as_array().cloned().unwrap_or_default() {
        if let Some(value) = entry["value"].as_str() {
            values.push(value.to_owned());
        }
        for nested in entry["options"].as_array().cloned().unwrap_or_default() {
            if let Some(value) = nested["value"].as_str() {
                values.push(value.to_owned());
            }
        }
    }
    values
}

pub(crate) fn config_options_json(response: &Value) -> Vec<Value> {
    response["result"]["configOptions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

pub(crate) fn update_config_options_json(update: &Value) -> Vec<Value> {
    update["params"]["update"]["configOptions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

pub(crate) fn acp_text_prompt(text: &str) -> Value {
    json!({
        "mode": "append",
        "content": [{ "type": "text", "text": text }]
    })
}

pub(crate) async fn acp_initialize(client: &mut AcpClient, version: u64) -> Value {
    if version == 1 {
        client.initialize_v1().await
    } else {
        client.initialize_v2().await
    }
}

pub(crate) async fn acp_prompt_text(client: &mut AcpClient, session_id: &str, text: &str) -> Value {
    client
        .call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": text }]
            }),
            |method, _| {
                if method == "session/request_permission" {
                    return json!({ "outcome": { "outcome": "selected", "optionId": "allow_once" } });
                }
                json!({})
            },
        )
        .await
}
