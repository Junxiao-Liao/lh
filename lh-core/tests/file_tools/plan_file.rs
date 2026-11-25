use std::sync::Arc;

use super::common::{AllowReviewer, Fixture, ScriptedProvider, text_response};
use lh_core::testing::session_plan::SessionPlan;
use lh_core::{NullEventSink, SessionCapabilities, TimestampMs, ToolCall, ToolRegistry, bootstrap};

fn tool_call(call_id: &str, tool_name: &str, arguments: serde_json::Value) -> ToolCall {
    ToolCall {
        call_id: call_id.to_owned(),
        tool_name: tool_name.to_owned(),
        arguments: arguments.to_string(),
    }
}

#[tokio::test]
async fn a_named_plan_file_is_read_and_edited_without_touching_the_session_plan() {
    let fixture = Fixture::new("plan-file").await;
    fixture.write_file("PLAN.md", "# Direction\n\n- [ ] ship the feature\n");
    let provider = ScriptedProvider::new(vec![
        lh_core::ModelResponse {
            text: None,
            tool_calls: vec![tool_call(
                "c1",
                "read",
                serde_json::json!({"path": "PLAN.md"}),
            )],
            usage: None,
            ..Default::default()
        },
        lh_core::ModelResponse {
            text: None,
            tool_calls: vec![tool_call(
                "c2",
                "edit",
                serde_json::json!({"files": [{"path": "PLAN.md", "edits": [
                    {"old_text": "- [ ] ship the feature", "new_text": "- [x] ship the feature"}
                ]}]}),
            )],
            usage: None,
            ..Default::default()
        },
        text_response("done"),
    ]);
    let runner = bootstrap::open_runner(
        &fixture.root,
        fixture.project.clone(),
        &fixture.id,
        SessionCapabilities {
            provider: provider.clone(),
            reviewer: Arc::new(AllowReviewer),
            answerer: Arc::new(lh_core::UnavailableAnswerer),
            asker: Arc::new(lh_core::UnavailableAsker),
            tools: ToolRegistry::new(),
            extensions: None,
            events: Arc::new(NullEventSink),
            model: "stub".to_owned(),
            thinking: 0.0,
            configuration: fixture.configuration.clone(),
            catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&std::env::temp_dir().join("lh-absent-catalog"))),
            apply_provider: None,
            apply_model: None,
            provider_factory: None,
        },
        TimestampMs(1),
    )
    .await
    .unwrap();
    runner
        .submit("work from PLAN.md", TimestampMs(2))
        .await
        .unwrap();
    runner.run_turns(&mut || TimestampMs(3)).await.unwrap();

    assert_eq!(
        std::fs::read_to_string(fixture.root.join("PLAN.md")).unwrap(),
        "# Direction\n\n- [x] ship the feature\n"
    );
    let plan = SessionPlan::new(&fixture.database);
    assert!(plan.entries().await.unwrap().is_empty());

    let requests = provider.requests.lock().unwrap();
    assert!(requests.len() >= 2);
    let rendered = format!("{:?}", requests[1].messages);
    assert!(rendered.contains("ship the feature"));
}
