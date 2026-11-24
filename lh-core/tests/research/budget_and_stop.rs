use std::sync::{Arc, atomic::AtomicBool};

use serde_json::json;

use lh_core::{
    DepthProfile, ResearchDepth, ResearchLaunch, ResearchRunState, StopReason, bootstrap,
    testing::project_state::research_run_database,
};

use super::harness::{
    ResearchFixture, ScriptedProvider, StubFetchTool, StubSearchTool, response_with_tokens,
    response_without_usage, stage_of,
};

#[tokio::test]
async fn shared_budget_stops_exploration_and_uses_reserve_for_synthesis() {
    let mut fixture = ResearchFixture::new().await;
    fixture.register_tool(Arc::new(StubSearchTool::ok(
        "web_search",
        json!([{"url": "https://docs.example/a", "title": "Doc A", "snippet": "A snippet"}]),
    )));
    fixture.register_tool(Arc::new(StubFetchTool::new(
        "web_fetch",
        vec![(
            "https://docs.example/a",
            200,
            "Doc A",
            "Turso is an in-process SQL database written in Rust.",
        )],
    )));
    fixture.set_config("research.search_tools", "web_search").await;
    fixture.set_config("research.fetch_tools", "web_fetch").await;

    let provider = Arc::new(ScriptedProvider::new(|_, req| match stage_of(req) {
        "plan" => Ok(response_with_tokens(
            r#"{"outline":["Overview"],"gaps":[{"id":"g1","description":"What is Turso?","priority":1},{"id":"g2","description":"Second gap","priority":2}]}"#,
            300,
            100,
        )),
        "gather" => Ok(response_with_tokens(
            r#"{"searches":[{"query":"Turso rust"}],"fetches":[],"reads":[]}"#,
            400,
            150,
        )),
        "reflect" => Ok(response_with_tokens(
            r#"{"answered_gap_ids":[],"unanswerable":false,"reason":"need more","new_gaps":[],"gap_notes":{}}"#,
            100,
            50,
        )),
        "synthesize" => {
            let prompt = match req.messages.first() {
                Some(lh_core::ModelMessage::User { text }) => text.clone(),
                _ => String::new(),
            };
            let passage_id = prompt
                .split("=== ")
                .nth(1)
                .and_then(|part| part.split_whitespace().next())
                .unwrap_or("p-00000000")
                .to_owned();
            let body = json!({
                "summary": "Turso overview",
                "sections": [{
                    "heading": "Overview",
                    "claims": [{
                        "text": "Turso is an in-process SQL database written in Rust.",
                        "citations": [{ "passage_id": passage_id, "quote": "in-process SQL database written in Rust" }]
                    }]
                }],
                "limitations": ["Exploration stopped due to budget."]
            });
            Ok(response_with_tokens(&body.to_string(), 80, 40))
        }
        "verify" => Ok(response_with_tokens(
            r#"{"verdicts":[{"claim_index":0,"verdict":"supported","rationale":"exact match"}]}"#,
            30,
            10,
        )),
        other => panic!("unexpected stage {other}"),
    }));

    let outcome = fixture
        .run_research(
            provider.clone(),
            ResearchLaunch {
                resume: None,
                question: Some("Explain Turso".to_owned()),
                depth: Some(ResearchDepth::Standard),
                context_brief: Some("User is building lh in Rust.".to_owned()),
                parent_session_id: None,
                parallel: Some(false),
                token_budget: Some(1_100),
                search_tools: None,
                fetch_tools: None,
            },
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .unwrap();

    assert_eq!(outcome.state, ResearchRunState::Completed);
    assert_eq!(outcome.stop_reason, StopReason::BudgetExhausted);
    assert!(outcome.tokens_spent <= outcome.token_budget + 50);
    assert_eq!(outcome.passages_retained, 1);
    assert!(outcome.verification.all_supported());
    assert!(research_run_database(&fixture.root, outcome.run_id.as_str()).is_file());
    let prompts = provider.seen_prompts();
    assert!(prompts[0].contains("User is building lh in Rust."));
    let listed = bootstrap::list_research_runs(&fixture.root).await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].run_id, outcome.run_id);
}

#[tokio::test]
async fn very_deep_stops_early_when_gaps_are_answered_and_estimator_charges_missing_usage() {
    let mut fixture = ResearchFixture::new().await;
    fixture.register_tool(Arc::new(StubSearchTool::ok(
        "web_search",
        json!([{"url": "https://example.org/fact", "title": "Fact", "snippet": "Fact"}]),
    )));
    fixture.register_tool(Arc::new(StubFetchTool::new(
        "web_fetch",
        vec![(
            "https://example.org/fact",
            200,
            "Fact",
            "Water boils at 100 degrees Celsius at standard pressure.",
        )],
    )));
    fixture.set_config("research.search_tools", "web_search").await;
    fixture.set_config("research.fetch_tools", "web_fetch").await;

    let provider = Arc::new(ScriptedProvider::new(|_, req| match stage_of(req) {
        "plan" => Ok(response_without_usage(
            r#"{"outline":["Physics"],"gaps":[{"id":"g1","description":"Boiling point of water","priority":1}]}"#,
        )),
        "gather" => Ok(response_without_usage(
            r#"{"searches":[{"query":"water boiling point"}],"fetches":[],"reads":[]}"#,
        )),
        "reflect" => Ok(response_without_usage(
            r#"{"answered_gap_ids":["g1"],"unanswerable":false,"reason":"answered","new_gaps":[],"gap_notes":{"g1":"resolved"}}"#,
        )),
        "synthesize" => {
            let prompt = match req.messages.first() {
                Some(lh_core::ModelMessage::User { text }) => text.clone(),
                _ => String::new(),
            };
            let passage_id = prompt
                .split("=== ")
                .nth(1)
                .and_then(|part| part.split_whitespace().next())
                .unwrap()
                .to_owned();
            let body = json!({
                "summary": "100 C",
                "sections": [{
                    "heading": "Physics",
                    "claims": [{
                        "text": "Water boils at 100 degrees Celsius at standard pressure.",
                        "citations": [{ "passage_id": passage_id }]
                    }]
                }],
                "limitations": []
            });
            Ok(response_without_usage(&body.to_string()))
        }
        "verify" => Ok(response_without_usage(
            r#"{"verdicts":[{"claim_index":0,"verdict":"supported","rationale":"stated verbatim"}]}"#,
        )),
        other => panic!("unexpected stage {other}"),
    }));

    let outcome = fixture
        .run_research(
            provider,
            ResearchLaunch {
                resume: None,
                question: Some("Boiling point of water?".to_owned()),
                depth: Some(ResearchDepth::VeryDeep),
                context_brief: None,
                parent_session_id: None,
                parallel: Some(false),
                token_budget: None,
                search_tools: None,
                fetch_tools: None,
            },
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .unwrap();

    assert_eq!(outcome.depth, ResearchDepth::VeryDeep);
    assert_eq!(
        outcome.token_budget,
        DepthProfile::for_depth(ResearchDepth::VeryDeep).token_budget
    );
    assert_eq!(outcome.stop_reason, StopReason::AnsweredGaps);
    assert!(outcome.tokens_spent > 0);
}

#[tokio::test]
async fn unanswerable_stop_reason_is_recorded_explicitly() {
    let fixture = ResearchFixture::new().await;
    let provider = Arc::new(ScriptedProvider::new(|_, req| match stage_of(req) {
        "plan" => Ok(response_with_tokens(
            r#"{"outline":["Result"],"gaps":[{"id":"g1","description":"Secret key","priority":1}]}"#,
            100,
            40,
        )),
        "gather" => Ok(response_with_tokens(
            r#"{"searches":[],"fetches":[],"reads":[]}"#,
            50,
            20,
        )),
        "reflect" => Ok(response_with_tokens(
            r#"{"answered_gap_ids":[],"unanswerable":true,"reason":"no source exists","new_gaps":[],"gap_notes":{}}"#,
            50,
            20,
        )),
        "synthesize" => Ok(response_with_tokens(
            r#"{"summary":"Unanswerable with available sources.","sections":[],"limitations":["No sources contain the requested secret."]}"#,
            60,
            30,
        )),
        other => panic!("unexpected stage {other}"),
    }));

    let outcome = fixture
        .run_research(
            provider,
            ResearchLaunch {
                resume: None,
                question: Some("What is the private key?".to_owned()),
                depth: Some(ResearchDepth::Quick),
                context_brief: None,
                parent_session_id: None,
                parallel: Some(false),
                token_budget: None,
                search_tools: None,
                fetch_tools: None,
            },
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .unwrap();

    assert_eq!(outcome.stop_reason, StopReason::Unanswerable);
    assert!(outcome.report_markdown.contains("Stop reason: unanswerable"));
}
