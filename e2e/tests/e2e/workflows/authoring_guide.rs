use std::sync::{Arc, Mutex};

use lh_e2e::fixtures::{MockWebBackendServer, WebReply};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, request_system_text, tool_output};
use serde_json::{Value, json};

use super::{
    opened_session::{in_opened_session, prepared_fixture, result_json, text},
    run_screen::tui_fixture,
    stop_and_resume::last_user_text,
};

const GUIDE: &str = include_str!("../../../../lh-core/skills/workflow-authoring/SKILL.md");

fn example() -> &'static str {
    GUIDE
        .split_once("```lua\n")
        .and_then(|(_, rest)| rest.split_once("\n```"))
        .map(|(script, _)| script)
        .unwrap()
}

fn answer(content: &Value) -> WebReply {
    WebReply::json(
        200,
        &json!({
            "choices": [{ "message": { "content": content.to_string() }, "finish_reason": "stop" }]
        }),
    )
}

fn bug(place: &str) -> Value {
    json!({ "place": place, "claim": "it breaks" })
}

#[tokio::test(flavor = "multi_thread")]
async fn the_example_of_the_guide_runs_and_says_what_it_left_out() {
    let refuting = Arc::new(Mutex::new(Vec::new()));
    let asked = Arc::clone(&refuting);
    let server = MockWebBackendServer::start(move |request| {
        let prompt = last_user_text(&request.json());
        if prompt.contains("Try to refute") {
            asked.lock().unwrap().push(prompt.clone());
            return answer(&json!({ "refuted": [2] }));
        }
        if prompt.contains("src/a.rs") {
            return answer(&json!({ "bugs": [bug("src/a.rs:1"), bug("src/a.rs:2")] }));
        }
        if prompt.contains("src/b.rs") {
            return answer(&json!({ "bugs": [bug("src/a.rs:1"), bug("src/b.rs:3")] }));
        }
        WebReply::json(400, &json!({ "error": { "message": "not now" } }))
    });
    let fixture = prepared_fixture("workflow-guide-example", &server.base_url());
    in_opened_session(&fixture, |session| async move {
        let script = format!(
            "local function main(...)\n{}\nend\nreturn main({{ files = {{ 'src/a.rs', 'src/b.rs', 'src/c.rs' }} }})",
            example()
        );
        let outcome = session.run(&script, None).await;
        assert_eq!(
            result_json(&outcome),
            json!({
                "confirmed": [bug("src/a.rs:1"), bug("src/b.rs:3")],
                "left_out": ["not reviewed: src/c.rs"]
            })
        );
    })
    .await;
    let asked = refuting.lock().unwrap();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(asked[0].contains("3. src/b.rs:3: it breaks"), "{asked:?}");
}

#[test]
fn the_guide_is_loaded_only_when_the_model_asks_for_it() {
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "guide".to_owned(),
            name: "skill".to_owned(),
            args: json!({ "name": "workflow-authoring" }),
        },
        text("ALL_DONE"),
    ]);
    let fixture = tui_fixture("workflow-guide", &server, "yolo");
    fixture.run_exec(&["how do I write a workflow?"]);
    assert!(tool_output(&server, "guide").contains(example()));
    let requests = server.recorded_json_requests();
    let system = request_system_text(&requests[0]);
    assert!(system.contains("- workflow-authoring"), "{system}");
    assert!(!system.contains("Try to refute"), "{system}");
    let tools = requests[0]["tools"].to_string();
    assert!(tools.contains("skill workflow-authoring"), "{tools}");
}
