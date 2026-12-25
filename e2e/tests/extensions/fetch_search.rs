use std::{fs, path::Path};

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

#[test]
fn a_truncated_extension_fetch_names_a_file_that_holds_the_whole_page() {
    let fixture = TestFixture::new("fetch-output-file");
    fixture.suppress_official_extensions();
    let web = MockWebBackendServer::start();
    let extension = fixture.write_extension(
        "short-fetch-ext",
        "name = \"short-fetch\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nprimitives = [\"fetch\"]\nkinds = [\"tool\"]\n",
        &format!(
            "register_tool(\"short_fetch\", \"Fetch a page\", {{ type = \"object\" }}, function() return \"saved at \" .. fetch(\"{}/page\", {{ max_bytes = 8 }}).output_file end)\n",
            web.base_url()
        ),
    );
    fixture.install_extension(&extension, None);
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "short-1".to_owned(),
                name: "short_fetch".to_owned(),
                args: json!({}),
            },
            MockTurnReply::Text {
                text: "fetched".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.run_exec(&["--json", "--allow-mutations", "fetch the page"]);

    let output = tool_output(&server, "short-1");
    let (_, saved) = output
        .split_once("saved at ")
        .unwrap_or_else(|| panic!("no saved file: {output}"));
    let path = Path::new(saved.lines().next().unwrap().trim());
    assert!(path.is_absolute(), "not absolute: {}", path.display());
    assert!(
        fs::read_to_string(path)
            .unwrap()
            .contains("WEB_MOCK_HTML_BODY")
    );
}
