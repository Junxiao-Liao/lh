use lh_e2e::fixtures::{MockWebBackendServer, TestFixture};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use serde_json::json;

#[test]
fn opt_in_searxng_and_firecrawl_route_to_mock_backends() {
    let fixture = TestFixture::new("opt-in-web-backends");
    let web = MockWebBackendServer::start();
    let base_url = web.base_url();
    assert!(
        fixture
            .run_lh(&["install", "official:search_searxng"])
            .status
            .success()
    );
    assert!(
        fixture
            .run_lh(&["install", "official:fetch_firecrawl"])
            .status
            .success()
    );
    let en_search = fixture.run_lh(&[
        "ext",
        "enable",
        "search_searxng",
        "--set",
        &format!("base_url={base_url}"),
    ]);
    assert!(
        en_search.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&en_search.stderr)
    );
    let en_fetch = fixture.run_lh(&[
        "ext",
        "enable",
        "fetch_firecrawl",
        "--set",
        &format!("base_url={base_url}"),
    ]);
    assert!(
        en_fetch.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&en_fetch.stderr)
    );

    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "sx-1".to_owned(),
                name: "searxng_search".to_owned(),
                args: json!({ "query": "lh resilience" }),
            },
            MockTurnReply::ToolCall {
                call_id: "fc-1".to_owned(),
                name: "firecrawl_fetch".to_owned(),
                args: json!({ "url": "https://example.invalid/article" }),
            },
            MockTurnReply::Text {
                text: "web backends ok".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.run_exec(&[
        "--json",
        "--allow-mutations",
        "search and fetch with opt-in backends",
    ]);

    assert!(tool_output(&server, "sx-1").contains("SEARXNG_MOCK_TITLE"));
    assert!(tool_output(&server, "fc-1").contains("FIRECRAWL_MOCK_MARKDOWN_CONTENT"));
    let paths = web.recorded_paths();
    assert!(
        paths.iter().any(|p| p.contains("/search")),
        "paths: {paths:?}"
    );
    assert!(
        paths.iter().any(|p| p.contains("/v1/scrape")),
        "paths: {paths:?}"
    );
}
