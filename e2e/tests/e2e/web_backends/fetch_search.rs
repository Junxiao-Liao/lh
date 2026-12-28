use std::{fs, path::Path};

use lh_e2e::fixtures::{MockWebBackendServer, TestFixture, WebReply};
use serde_json::json;

use crate::extensions::backend_support::{call_tools, enable_backend, parse_output};

#[test]
fn opt_in_searxng_and_firecrawl_route_to_mock_backends() {
    let fixture = TestFixture::new("opt-in-web-backends");
    let web = MockWebBackendServer::start(|request| match request.path.as_str() {
        "/search" => WebReply::json(
            200,
            &json!({
                "results": [{
                    "title": "SEARXNG_MOCK_TITLE",
                    "url": "https://example.invalid/searxng-result",
                    "content": "SEARXNG_MOCK_SNIPPET"
                }]
            }),
        ),
        "/v1/scrape" => WebReply::json(
            200,
            &json!({
                "success": true,
                "data": {
                    "markdown": "FIRECRAWL_MOCK_MARKDOWN_CONTENT",
                    "metadata": {
                        "title": "FIRECRAWL_MOCK_TITLE",
                        "sourceURL": "https://example.invalid/firecrawl-page",
                        "statusCode": 404
                    }
                }
            }),
        ),
        _ => WebReply::json(404, &json!({ "error": "not found" })),
    });
    let base_url = format!("base_url={}", web.base_url());
    enable_backend(&fixture, "search_searxng", &[&base_url]);
    enable_backend(&fixture, "fetch_firecrawl", &[&base_url]);
    let outputs = call_tools(
        &fixture,
        &[
            ("searxng_search", json!({ "query": "lh resilience" })),
            (
                "firecrawl_fetch",
                json!({ "url": "https://example.invalid/article" }),
            ),
        ],
    );

    assert!(outputs[0].contains("SEARXNG_MOCK_TITLE"), "{outputs:?}");
    assert_eq!(
        parse_output(&outputs[1]),
        json!({
            "backend": "firecrawl",
            "final_url": "https://example.invalid/article",
            "status": 404,
            "title": "FIRECRAWL_MOCK_TITLE",
            "text": "FIRECRAWL_MOCK_MARKDOWN_CONTENT"
        })
    );
    assert_eq!(web.requests_to("GET", "/search").len(), 1);
    assert_eq!(web.requests_to("POST", "/v1/scrape").len(), 1);
}

#[test]
fn searxng_results_with_escaped_emoji_and_broken_escapes_are_decoded() {
    let fixture = TestFixture::new("searxng-emoji");
    let web = MockWebBackendServer::start(|_| {
        WebReply::raw_json(
            200,
            r#"{"query": "rocket", "results": [
                {"title": "Rocket \ud83d\ude80 launch", "url": "https://example.invalid/rocket", "content": "caf\u00e9 \u2014 lone \ud83d half, back\\slash \\ud83d", "publishedDate": null},
                {"title": "Tail \ude80", "url": "https://example.invalid/tail", "content": "\ud83d\u0041"}
            ]}"#,
        )
    });
    enable_backend(
        &fixture,
        "search_searxng",
        &[&format!("base_url={}", web.base_url())],
    );
    let outputs = call_tools(
        &fixture,
        &[("searxng_search", json!({ "query": "rocket" }))],
    );
    let output = parse_output(&outputs[0]);

    assert_eq!(output["results"][0]["title"], "Rocket 🚀 launch");
    assert_eq!(
        output["results"][0]["snippet"],
        "café — lone \u{FFFD} half, back\\slash \\ud83d"
    );
    assert_eq!(output["results"][1]["title"], "Tail \u{FFFD}");
    assert_eq!(output["results"][1]["snippet"], "\u{FFFD}A");
}

#[test]
fn a_truncated_extension_fetch_names_a_file_that_holds_the_whole_page() {
    let fixture = TestFixture::new("fetch-output-file");
    fixture.suppress_official_extensions();
    let web = MockWebBackendServer::start(|_| WebReply::json(200, &json!("WHOLE_PAGE_CONTENT")));
    let extension = fixture.write_extension(
        "short-fetch-ext",
        "name = \"short-fetch\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nprimitives = [\"fetch\"]\nkinds = [\"tool\"]\n",
        &format!(
            "register_tool(\"short_fetch\", \"Fetch a page\", {{ type = \"object\" }}, function() return \"saved at \" .. fetch(\"{}/page\", {{ max_bytes = 8 }}).output_file end)\n",
            web.base_url()
        ),
    );
    fixture.install_extension(&extension, None);

    let outputs = call_tools(&fixture, &[("short_fetch", json!({}))]);
    let (_, saved) = outputs[0]
        .split_once("saved at ")
        .expect("the extension reports the saved file");
    let path = Path::new(saved.lines().next().unwrap().trim());
    assert!(path.is_absolute(), "not absolute: {}", path.display());
    assert!(
        fs::read_to_string(path)
            .unwrap()
            .contains("WHOLE_PAGE_CONTENT")
    );
}
