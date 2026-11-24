use std::sync::{Arc, atomic::AtomicBool};

use serde_json::json;

use lh_core::{
    ResearchDepth, ResearchLaunch, StopReason,
    testing::research::{
        ResearchDefaultDepthKey, ResearchFetchToolsKey, ResearchParallelKey, ResearchSearchToolsKey,
        ResearchStore, SourceStatus, open_existing_research_database,
    },
};

use super::harness::{
    ResearchFixture, ScriptedProvider, StubFetchTool, StubSearchTool, response_with_tokens,
    stage_of,
};

#[tokio::test]
async fn multi_backend_search_disables_broken_backend_dedups_urls_and_records_fetch_failure() {
    let mut fixture = ResearchFixture::new().await;
    let broken_search = Arc::new(StubSearchTool::failing("broken_search"));
    let malformed_search = Arc::new(StubSearchTool::malformed("malformed_search"));
    let healthy_search = Arc::new(StubSearchTool::ok(
        "healthy_search",
        json!([
            {"url": "https://docs.example/good?utm_campaign=1", "title": "Good", "snippet": "Good snippet"},
            {"url": "https://www.docs.example/good/#frag", "title": "Good Dup", "snippet": "Dup"},
            {"url": "https://docs.example/missing", "title": "Missing", "snippet": "Will 404"}
        ]),
    ));
    let fetch = Arc::new(StubFetchTool::new(
        "web_fetch",
        vec![(
            "https://docs.example/good",
            200,
            "Good",
            "Multi-backend search merged results cleanly.",
        )],
    ));
    fixture.register_tool(broken_search.clone());
    fixture.register_tool(malformed_search.clone());
    fixture.register_tool(healthy_search.clone());
    fixture.register_tool(fetch.clone());

    fixture
        .set_config(
            "research.search_tools",
            "broken_search, malformed_search, healthy_search",
        )
        .await;
    fixture.set_config("research.fetch_tools", "web_fetch").await;
    fixture.set_config("research.default_depth", "deep").await;
    fixture.set_config("research.parallel", "true").await;

    let cfg = fixture.configuration.get();
    assert_eq!(
        ResearchSearchToolsKey::resolve(&cfg),
        vec!["broken_search", "malformed_search", "healthy_search"]
    );
    assert_eq!(ResearchFetchToolsKey::resolve(&cfg), vec!["web_fetch"]);
    assert_eq!(ResearchDefaultDepthKey::resolve(&cfg), ResearchDepth::Deep);
    assert!(ResearchParallelKey::resolve(&cfg));

    let provider = Arc::new(ScriptedProvider::new(|_, req| match stage_of(req) {
        "plan" => Ok(response_with_tokens(
            r#"{"outline":["Backends"],"gaps":[{"id":"g1","description":"First search","priority":1},{"id":"g2","description":"Second search","priority":2}]}"#,
            100,
            40,
        )),
        "gather" => Ok(response_with_tokens(
            r#"{"searches":[{"query":"multi backend"}],"fetches":[],"reads":[]}"#,
            70,
            20,
        )),
        "reflect" => Ok(response_with_tokens(
            r#"{"answered_gap_ids":["g1","g2"],"unanswerable":false,"reason":"done","new_gaps":[],"gap_notes":{}}"#,
            60,
            20,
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
                "summary": "Healthy backend succeeded",
                "sections": [{
                    "heading": "Backends",
                    "claims": [{
                        "text": "Multi-backend search merged results cleanly.",
                        "citations": [{ "passage_id": passage_id }]
                    }]
                }],
                "limitations": ["One URL failed to fetch."]
            });
            Ok(response_with_tokens(&body.to_string(), 80, 40))
        }
        "verify" => Ok(response_with_tokens(
            r#"{"verdicts":[{"claim_index":0,"verdict":"supported","rationale":"verbatim"}]}"#,
            30,
            10,
        )),
        other => panic!("unexpected stage {other}"),
    }));

    let outcome = fixture
        .run_research(
            provider,
            ResearchLaunch {
                resume: None,
                question: Some("Test multi-backend fallback".to_owned()),
                depth: None,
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

    assert_eq!(outcome.depth, ResearchDepth::Deep);
    assert_eq!(outcome.stop_reason, StopReason::AnsweredGaps);
    assert_eq!(broken_search.call_count(), 1);
    assert_eq!(malformed_search.call_count(), 1);
    assert_eq!(healthy_search.call_count(), 1);
    assert_eq!(fetch.count_for("good"), 1);
    assert_eq!(fetch.count_for("missing"), 1);
    assert_eq!(outcome.passages_retained, 1);
    assert!(outcome.verification.all_supported());

    let db = open_existing_research_database(&fixture.root, &outcome.run_id)
        .await
        .unwrap()
        .unwrap();
    let store = ResearchStore::new(&db);
    let failed = store
        .source("https://docs.example/missing")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(failed.status, SourceStatus::Failed);
}
