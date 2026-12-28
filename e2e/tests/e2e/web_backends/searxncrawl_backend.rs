use std::sync::atomic::{AtomicUsize, Ordering};

use lh_e2e::fixtures::{MockWebBackendServer, TestFixture, WebReply, WebRequest};
use serde_json::{Value, json};

use crate::extensions::backend_support::{call_tools, enable_backend, offered_tools, parse_output};

fn event_stream(message: &Value) -> WebReply {
    let log = json!({
        "jsonrpc": "2.0",
        "method": "notifications/message",
        "params": { "level": "info", "data": "working" }
    });
    WebReply::raw_json(
        200,
        format!("event: message\r\ndata: {log}\r\n\r\nevent: message\r\ndata: {message}\r\n\r\n"),
    )
    .with_header("content-type", "text/event-stream")
}

fn tool_text(name: &str, arguments: &Value) -> Value {
    match name {
        "search" => json!({
            "query": arguments["query"],
            "number_of_results": 2,
            "results": [
                {
                    "title": "First hit",
                    "url": "https://example.invalid/first",
                    "content": "first snippet",
                    "publishedDate": "2026-01-02T00:00:00",
                    "providers": ["searxng"]
                },
                {
                    "title": "Second hit",
                    "url": "https://example.invalid/second",
                    "content": "second snippet",
                    "publishedDate": "",
                    "providers": ["searxng"]
                }
            ]
        }),
        _ => {
            let is_broken = arguments["urls"][0] == "https://example.invalid/broken";
            json!({
                "crawled_at": "2026-01-02T00:00:00Z",
                "documents": [{
                    "request_url": arguments["urls"][0],
                    "final_url": "https://example.invalid/final",
                    "status": if is_broken { "failed" } else { "success" },
                    "markdown": if is_broken { "" } else { "# Rendered page" },
                    "error_message": if is_broken { json!("Timeout 40000ms exceeded") } else { Value::Null },
                    "metadata": { "title": "Rendered title", "status_code": 200 },
                    "references": []
                }],
                "summary": {}
            })
        }
    }
}

fn searxncrawl_that_drops_every_session_after_one_call()
-> impl Fn(&WebRequest) -> WebReply + Send + Sync + 'static {
    let opened_sessions = AtomicUsize::new(0);
    let answered_calls = AtomicUsize::new(0);
    move |request| {
        if request.method != "POST" || request.path != "/mcp" {
            return WebReply::raw_json(404, "Not Found");
        }
        let accept = request.header("accept").unwrap_or_default();
        if !accept.contains("application/json") || !accept.contains("text/event-stream") {
            return WebReply::raw_json(406, "Not Acceptable");
        }
        let message = request.json();
        if message["method"] == "initialize" {
            let session = opened_sessions.fetch_add(1, Ordering::SeqCst) + 1;
            return event_stream(&json!({
                "jsonrpc": "2.0",
                "id": message["id"],
                "result": {
                    "protocolVersion": "2025-06-18",
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "searxNcrawl", "version": "1" }
                }
            }))
            .with_header("mcp-session-id", &format!("session-{session}"));
        }
        let current_session = format!("session-{}", answered_calls.load(Ordering::SeqCst) + 1);
        match request.header("mcp-session-id") {
            None => return WebReply::raw_json(400, r#"{"error":"Missing session ID"}"#),
            Some(session) if session != current_session => {
                return WebReply::raw_json(404, r#"{"error":"Session not found"}"#);
            }
            Some(_) => {}
        }
        if message["method"] == "notifications/initialized" {
            return WebReply::raw_json(202, "");
        }
        answered_calls.fetch_add(1, Ordering::SeqCst);
        let name = message["params"]["name"].as_str().unwrap_or_default();
        let text = tool_text(name, &message["params"]["arguments"]);
        event_stream(&json!({
            "jsonrpc": "2.0",
            "id": message["id"],
            "result": {
                "content": [{ "type": "text", "text": text.to_string() }],
                "isError": false
            }
        }))
    }
}

fn arguments_of_calls_to(server: &MockWebBackendServer, name: &str) -> Vec<Value> {
    server
        .requests_to("POST", "/mcp")
        .iter()
        .map(WebRequest::json)
        .filter(|message| message["method"] == "tools/call" && message["params"]["name"] == name)
        .map(|message| message["params"]["arguments"].clone())
        .collect()
}

#[test]
fn searxncrawl_searches_and_crawls_through_its_mcp_endpoint() {
    let fixture = TestFixture::new("searxncrawl-mcp");
    fixture.suppress_official_extensions();
    let server = MockWebBackendServer::start(searxncrawl_that_drops_every_session_after_one_call());
    enable_backend(
        &fixture,
        "web_searxncrawl",
        &[&format!("base_url={}", server.base_url())],
    );

    let outputs = call_tools(
        &fixture,
        &[
            (
                "searxncrawl_search",
                json!({ "query": "self-hosted search", "limit": 5 }),
            ),
            (
                "searxncrawl_fetch",
                json!({ "url": "https://example.invalid/page" }),
            ),
            (
                "searxncrawl_fetch",
                json!({ "url": "https://example.invalid/broken" }),
            ),
        ],
    );

    assert_eq!(
        parse_output(&outputs[0]),
        json!({
            "backend": "searxncrawl",
            "results": [
                {
                    "title": "First hit",
                    "url": "https://example.invalid/first",
                    "snippet": "first snippet",
                    "published_at": "2026-01-02T00:00:00"
                },
                {
                    "title": "Second hit",
                    "url": "https://example.invalid/second",
                    "snippet": "second snippet"
                }
            ]
        })
    );
    assert_eq!(
        parse_output(&outputs[1]),
        json!({
            "backend": "searxncrawl",
            "final_url": "https://example.invalid/final",
            "status": 200,
            "title": "Rendered title",
            "text": "# Rendered page"
        })
    );
    assert!(
        outputs[2].contains("Timeout 40000ms exceeded"),
        "{}",
        outputs[2]
    );
    assert_eq!(
        arguments_of_calls_to(&server, "search"),
        [json!({ "query": "self-hosted search", "max_results": 5 })]
    );
    assert_eq!(
        arguments_of_calls_to(&server, "crawl").first(),
        Some(&json!({
            "urls": ["https://example.invalid/page"],
            "output_format": "json",
            "timeout": 115
        }))
    );
}

fn searcrawl(request: &WebRequest) -> WebReply {
    if request.method != "POST" || request.path != "/search" {
        return WebReply::raw_json(404, r#"{"detail":"Not Found"}"#);
    }
    let body = request.json();
    if body["limit"].as_u64().is_none_or(|limit| limit > 20) {
        return WebReply::raw_json(422, r#"{"detail":"limit"}"#);
    }
    if body["query"] == "nothing" {
        return WebReply::raw_json(404, r#"{"detail":"未找到搜索结果"}"#);
    }
    let page = format!("# Page\n\n{}", "é".repeat(400));
    WebReply::json(
        200,
        &json!({
            "content": page,
            "success_count": 1,
            "failed_urls": [],
            "results": [{
                "url": "https://example.invalid/page",
                "title": "Page title",
                "markdown": page,
                "content": page
            }]
        }),
    )
}

#[test]
fn searcrawl_searches_through_its_rest_api_and_offers_no_fetch_tool() {
    let fixture = TestFixture::new("searcrawl-rest");
    fixture.suppress_official_extensions();
    let server = MockWebBackendServer::start(searcrawl);
    enable_backend(
        &fixture,
        "web_searxncrawl",
        &[
            "server=searcrawl",
            &format!("base_url={}", server.base_url()),
        ],
    );

    let outputs = call_tools(
        &fixture,
        &[
            (
                "searxncrawl_search",
                json!({ "query": "crawled pages", "limit": 50 }),
            ),
            ("searxncrawl_search", json!({ "query": "nothing" })),
        ],
    );

    let found = parse_output(&outputs[0]);
    let result = &found["results"][0];
    assert_eq!(found["backend"], "searcrawl");
    assert_eq!(result["title"], "Page title");
    assert_eq!(result["url"], "https://example.invalid/page");
    assert_eq!(
        result["content"],
        format!("# Page\n\n{}", "é".repeat(400)),
        "{found}"
    );
    assert_eq!(result["snippet"], format!("# Page {}", "é".repeat(292)));
    assert_eq!(
        parse_output(&outputs[1]),
        json!({ "backend": "searcrawl", "results": [] })
    );
    let tools = offered_tools(&fixture, &[]);
    assert!(
        tools.contains(&"searxncrawl_search".to_owned()),
        "{tools:?}"
    );
    assert!(
        !tools.contains(&"searxncrawl_fetch".to_owned()),
        "{tools:?}"
    );
}

#[test]
fn searcrawl_search_fails_when_the_base_url_leads_to_another_service() {
    let fixture = TestFixture::new("searcrawl-wrong-address");
    fixture.suppress_official_extensions();
    let server = MockWebBackendServer::start(searcrawl);
    enable_backend(
        &fixture,
        "web_searxncrawl",
        &[
            "server=searcrawl",
            &format!("base_url={}/elsewhere", server.base_url()),
        ],
    );

    let outputs = call_tools(
        &fixture,
        &[("searxncrawl_search", json!({ "query": "crawled pages" }))],
    );

    assert!(
        outputs[0].contains("SearCrawl search failed (HTTP 404)"),
        "{}",
        outputs[0]
    );
}
