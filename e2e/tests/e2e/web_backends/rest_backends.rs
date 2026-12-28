use lh_e2e::fixtures::{MockWebBackendServer, TestFixture, WebReply, WebRequest};
use serde_json::{Value, json};

use crate::extensions::backend_support::{call_tools, enable_backend, parse_output};

const LONG_ARTICLE_CHARACTERS: usize = 45_000;
const SEARCHARVESTER_PAGE_CHARACTERS: usize = 25_000;

fn long_article() -> String {
    ('a'..='z').cycle().take(LONG_ARTICLE_CHARACTERS).collect()
}

fn searcharvester_page(url: &Value, page: usize) -> WebReply {
    let content: String = long_article()
        .chars()
        .skip((page - 1) * SEARCHARVESTER_PAGE_CHARACTERS)
        .take(SEARCHARVESTER_PAGE_CHARACTERS)
        .collect();
    let total_pages = LONG_ARTICLE_CHARACTERS.div_ceil(SEARCHARVESTER_PAGE_CHARACTERS);
    let mut pages = json!({
        "current": page,
        "total": total_pages,
        "page_size": SEARCHARVESTER_PAGE_CHARACTERS
    });
    if page < total_pages {
        pages["next"] = json!(format!("/extract/0123456789abcdef/{}", page + 1));
    }
    WebReply::json(
        200,
        &json!({
            "id": "0123456789abcdef",
            "url": url,
            "title": "Long article",
            "format": "md",
            "size": "f",
            "content": content,
            "chars": content.len(),
            "total_chars": LONG_ARTICLE_CHARACTERS,
            "pages": pages
        }),
    )
}

fn searcharvester(request: &WebRequest) -> WebReply {
    let body = request.json();
    if request.method == "POST" && request.header("x-searcharvester-client").is_none() {
        return WebReply::raw_json(
            403,
            r#"{"detail":"x-searcharvester-client header required"}"#,
        );
    }
    match (request.method.as_str(), request.path.as_str()) {
        ("POST", "/search") => WebReply::json(
            200,
            &json!({
                "query": body["query"],
                "results": [{
                    "url": "https://example.invalid/found",
                    "title": "Found",
                    "content": "short snippet",
                    "score": 0.9,
                    "raw_content": null
                }]
            }),
        ),
        ("POST", "/extract") if body["url"] == "https://example.invalid/empty" => {
            WebReply::raw_json(422, r#"{"detail":"страница без содержимого"}"#)
        }
        ("POST", "/extract") if body["url"].is_string() && body["size"] == "f" => {
            searcharvester_page(&body["url"], 1)
        }
        ("GET", "/extract/0123456789abcdef/2") => searcharvester_page(&Value::Null, 2),
        _ => WebReply::raw_json(422, r#"{"detail":"Field required: url"}"#),
    }
}

#[test]
fn searcharvester_sends_the_client_header_and_reads_every_page_of_an_article() {
    let fixture = TestFixture::new("searcharvester");
    fixture.suppress_official_extensions();
    let server = MockWebBackendServer::start(searcharvester);
    enable_backend(
        &fixture,
        "web_searcharvester",
        &[&format!("base_url={}", server.base_url())],
    );

    let outputs = call_tools(
        &fixture,
        &[
            (
                "searcharvester_search",
                json!({ "query": "articles", "limit": 3 }),
            ),
            (
                "searcharvester_fetch",
                json!({ "url": "https://example.invalid/article" }),
            ),
            (
                "searcharvester_fetch",
                json!({ "url": "https://example.invalid/empty" }),
            ),
        ],
    );

    assert_eq!(
        parse_output(&outputs[0]),
        json!({
            "backend": "searcharvester",
            "results": [{
                "title": "Found",
                "url": "https://example.invalid/found",
                "snippet": "short snippet"
            }]
        })
    );
    assert_eq!(
        parse_output(&outputs[1]),
        json!({
            "backend": "searcharvester",
            "final_url": "https://example.invalid/article",
            "title": "Long article",
            "text": long_article(),
            "complete": true
        })
    );
    assert!(
        outputs[2].contains("HTTP 422") && outputs[2].contains("страница без содержимого"),
        "{}",
        outputs[2]
    );
}

fn openserp(request: &WebRequest) -> WebReply {
    if request.method != "GET" || request.path != "/google/search" {
        return WebReply::raw_json(404, r#"{"error":"not found"}"#);
    }
    let extracted_results = request
        .query
        .split('&')
        .find_map(|parameter| parameter.strip_prefix("extract="))
        .map_or(0, |depth| match depth {
            "true" => 1,
            "false" => 0,
            number => number.parse::<usize>().unwrap_or(0),
        });
    let results: Vec<Value> = (1..=3)
        .map(|rank| {
            let mut result = json!({
                "rank": rank,
                "type": "organic",
                "engine": "google",
                "title": format!("Hit {rank}"),
                "url": format!("https://example.invalid/{rank}"),
                "domain": "example.invalid",
                "snippet": format!("snippet {rank}")
            });
            if rank <= extracted_results {
                result["extracted"] = match rank {
                    2 => json!({ "error": "page is gone" }),
                    _ => json!({ "format": "markdown", "content": format!("# Page {rank}") }),
                };
            }
            result
        })
        .collect();
    WebReply::json(200, &json!({ "meta": {}, "results": results }))
}

#[test]
fn openserp_returns_the_extracted_text_of_the_top_results() {
    let fixture = TestFixture::new("openserp-extract");
    fixture.suppress_official_extensions();
    let server = MockWebBackendServer::start(openserp);
    enable_backend(
        &fixture,
        "search_openserp",
        &[
            &format!("base_url={}", server.base_url()),
            "extract_markdown=true",
        ],
    );

    let outputs = call_tools(
        &fixture,
        &[
            ("openserp_search", json!({ "query": "pages", "limit": 3 })),
            (
                "openserp_search",
                json!({ "query": "pages", "limit": 1, "extract_markdown": false }),
            ),
        ],
    );

    assert_eq!(
        parse_output(&outputs[0]),
        json!({
            "engine": "google",
            "backend": "openserp",
            "results": [
                {
                    "title": "Hit 1",
                    "url": "https://example.invalid/1",
                    "snippet": "snippet 1",
                    "content": "# Page 1"
                },
                { "title": "Hit 2", "url": "https://example.invalid/2", "snippet": "snippet 2" },
                {
                    "title": "Hit 3",
                    "url": "https://example.invalid/3",
                    "snippet": "snippet 3",
                    "content": "# Page 3"
                }
            ]
        })
    );
    assert_eq!(
        parse_output(&outputs[1])["results"],
        json!([{ "title": "Hit 1", "url": "https://example.invalid/1", "snippet": "snippet 1" }])
    );
}

fn crawl4ai(request: &WebRequest) -> WebReply {
    if request.method != "POST" || request.path != "/crawl" {
        return WebReply::raw_json(404, r#"{"detail":"Not Found"}"#);
    }
    let url = request.json()["urls"][0].clone();
    let page = if url == "https://example.invalid/down" {
        json!({
            "url": url,
            "success": false,
            "status_code": null,
            "error_message": "net::ERR_CONNECTION_REFUSED",
            "html": "",
            "markdown": null
        })
    } else {
        json!({
            "url": url,
            "success": true,
            "status_code": 302,
            "redirected_status_code": 404,
            "error_message": null,
            "html": "<h1>Rendered page</h1>",
            "markdown": { "raw_markdown": "# Rendered page", "fit_markdown": "" }
        })
    };
    WebReply::json(200, &json!({ "success": true, "results": [page] }))
}

#[test]
fn crawl4ai_reports_the_final_page_status_and_a_page_it_could_not_load() {
    let fixture = TestFixture::new("crawl4ai-status");
    fixture.suppress_official_extensions();
    let server = MockWebBackendServer::start(crawl4ai);
    enable_backend(
        &fixture,
        "fetch_crawl4ai",
        &[&format!("base_url={}", server.base_url())],
    );

    let outputs = call_tools(
        &fixture,
        &[
            (
                "crawl4ai_fetch",
                json!({ "url": "https://example.invalid/moved" }),
            ),
            (
                "crawl4ai_fetch",
                json!({ "url": "https://example.invalid/down" }),
            ),
        ],
    );

    assert_eq!(
        parse_output(&outputs[0]),
        json!({
            "backend": "crawl4ai",
            "final_url": "https://example.invalid/moved",
            "status": 404,
            "text": "# Rendered page"
        })
    );
    assert!(
        outputs[1].contains("net::ERR_CONNECTION_REFUSED"),
        "{}",
        outputs[1]
    );
}

#[test]
fn crawl4ai_applies_the_configured_and_the_requested_cache_mode() {
    let fixture = TestFixture::new("crawl4ai-cache-mode");
    fixture.suppress_official_extensions();
    let server = MockWebBackendServer::start(crawl4ai);
    enable_backend(
        &fixture,
        "fetch_crawl4ai",
        &[&format!("base_url={}", server.base_url())],
    );
    let url = "https://example.invalid/page";

    call_tools(
        &fixture,
        &[
            ("crawl4ai_fetch", json!({ "url": url })),
            (
                "crawl4ai_fetch",
                json!({ "url": url, "cache_mode": "bypass" }),
            ),
        ],
    );

    let crawl_request = |cache_mode: &str| {
        json!({
            "urls": [url],
            "crawler_config": {
                "type": "CrawlerRunConfig",
                "params": { "cache_mode": cache_mode }
            }
        })
    };
    let requests: Vec<Value> = server
        .requests_to("POST", "/crawl")
        .iter()
        .map(WebRequest::json)
        .collect();
    assert_eq!(
        requests,
        [crawl_request("enabled"), crawl_request("bypass")]
    );
}
