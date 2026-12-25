use std::{
    fs,
    path::{Path, PathBuf},
};

use lh_e2e::fixtures::{
    MockWebBackendServer, TestFixture, WebReply, WebRequest, query_count, query_strings,
};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use serde_json::{Value, json};

use super::{backend_support::enable_backend, command_backends::enable_ddgs};

fn json_turn(value: &Value) -> MockTurnReply {
    MockTurnReply::Text {
        text: value.to_string(),
        delay_ms: 0,
    }
}

fn research_turns(fetches: &[&str]) -> Vec<MockTurnReply> {
    vec![
        MockTurnReply::ToolCall {
            call_id: "research".to_owned(),
            name: "deep_research".to_owned(),
            args: json!({
                "action": "run",
                "question": "how do self-hosted backends work",
                "depth": "quick",
                "parallel": false
            }),
        },
        json_turn(&json!({
            "outline": ["backends"],
            "gaps": [{ "id": "gap-one", "description": "backend evidence", "priority": 1 }]
        })),
        json_turn(&json!({
            "searches": [{ "query": "self-hosted backends", "scope": null, "limit": 5 }],
            "fetches": fetches,
            "reads": []
        })),
        json_turn(&json!({ "answered_gap_ids": ["gap-one"], "unanswerable": false })),
        json_turn(&json!({ "summary": "backends answered", "sections": [], "limitations": [] })),
        MockTurnReply::Text {
            text: "research finished".to_owned(),
            delay_ms: 0,
        },
    ]
}

fn run_research(fixture: &TestFixture, fetches: &[&str]) -> (PathBuf, String) {
    let server = MockLlmServer::start(research_turns(fetches), "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.run_exec(&["--json", "--allow-mutations", "research the backends"]);
    let output = tool_output(&server, "research");
    let database = fs::read_dir(fixture.deep_research_dir())
        .expect(&output)
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|extension| extension == "db"))
        .expect(&output);
    (database, output)
}

async fn recorded_sources(database: &Path) -> Vec<String> {
    query_strings(
        database,
        "SELECT canonical_locator || ' ' || source_kind || ' ' || tool_name || ' ' || status || ' ' || COALESCE(http_status, '-') FROM deep_research_source ORDER BY canonical_locator",
    )
    .await
}

fn searxng_and_firecrawl(request: &WebRequest) -> WebReply {
    match request.path.as_str() {
        "/search" => WebReply::json(
            200,
            &json!({
                "results": [{
                    "title": "Search hit",
                    "url": "https://example.invalid/hit",
                    "content": "snippet about self-hosted backends"
                }]
            }),
        ),
        "/v1/scrape" => {
            let is_missing = request.json()["url"] == "https://example.invalid/missing";
            WebReply::json(
                200,
                &json!({
                    "success": true,
                    "data": {
                        "markdown": "page text about self-hosted backends",
                        "metadata": {
                            "title": "Fetched page",
                            "statusCode": if is_missing { 404 } else { 200 }
                        }
                    }
                }),
            )
        }
        _ => WebReply::json(404, &json!({ "error": "not found" })),
    }
}

#[tokio::test]
async fn deep_research_gathers_evidence_through_opt_in_search_and_fetch_backends() {
    let fixture = TestFixture::new("research-opt-in");
    fixture.suppress_official_extensions();
    let web = MockWebBackendServer::start(searxng_and_firecrawl);
    let base_url = format!("base_url={}", web.base_url());
    enable_backend(&fixture, "search_searxng", &[&base_url]);
    enable_backend(&fixture, "fetch_firecrawl", &[&base_url]);

    let (database, output) = run_research(
        &fixture,
        &[
            "https://example.invalid/article",
            "https://example.invalid/missing",
        ],
    );

    assert_eq!(
        recorded_sources(&database).await,
        [
            "https://example.invalid/article web_fetch firecrawl_fetch fetched 200",
            "https://example.invalid/hit web_fetch firecrawl_fetch fetched 200",
            "https://example.invalid/missing web_fetch firecrawl_fetch failed 404",
        ],
        "{output}"
    );
    assert_eq!(
        query_count(&database, "SELECT COUNT(*) FROM deep_research_passage").await,
        2,
        "{output}"
    );
    assert_eq!(web.requests_to("GET", "/search").len(), 1);
}

#[tokio::test]
async fn deep_research_keeps_ddgs_snippets_as_evidence() {
    let fixture = TestFixture::new("research-ddgs");
    fixture.suppress_official_extensions();
    enable_ddgs(
        &fixture,
        "",
        Some(
            r#"[{"title": "Hit", "href": "https://example.invalid/hit", "body": "snippet evidence"}]"#,
        ),
    );

    let (database, output) = run_research(&fixture, &[]);

    assert_eq!(
        recorded_sources(&database).await,
        ["https://example.invalid/hit web_snippet search fetched -"],
        "{output}"
    );
}
