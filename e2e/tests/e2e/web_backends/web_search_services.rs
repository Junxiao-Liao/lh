use lh_e2e::fixtures::{MockWebBackendServer, TestFixture, WebReply, WebRequest};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

use crate::extensions::backend_support::{
    call_tools, call_tools_with_environment, enable_backend, offered_tools, parse_output,
};

const KEY: &str = "search-key-1234567890";
const FOUND: &str = "https://example.invalid/found";
const DAY: &str = "2026-12-01";

struct Service {
    id: &'static str,
    path: &'static str,
    key_header: (&'static str, &'static str),
    question: Value,
    answer: Value,
}

fn services() -> Vec<Service> {
    let listed = |fields: Value| json!({ "results": [fields] });
    vec![
        Service {
            id: "deepseek",
            path: "/v1/tools/search",
            key_header: ("authorization", "Bearer "),
            question: json!({ "query": "rust", "count": 3 }),
            answer: listed(
                json!({ "title": "Found", "url": FOUND, "snippet": "short", "summary": "words", "content": "", "date": DAY }),
            ),
        },
        Service {
            id: "tavily",
            path: "/search",
            key_header: ("authorization", "Bearer "),
            question: json!({ "query": "rust", "max_results": 3, "include_published_date": true }),
            answer: listed(
                json!({ "title": "Found", "url": FOUND, "content": "words", "published_date": DAY }),
            ),
        },
        Service {
            id: "exa",
            path: "/search",
            key_header: ("x-api-key", ""),
            question: json!({ "query": "rust", "numResults": 3, "contents": { "highlights": true } }),
            answer: listed(
                json!({ "title": "Found", "url": FOUND, "highlights": ["words"], "publishedDate": DAY }),
            ),
        },
        Service {
            id: "brave",
            path: "/res/v1/web/search",
            key_header: ("x-subscription-token", ""),
            question: json!({ "q": "rust", "count": 3, "text_decorations": false }),
            answer: json!({ "web": listed(
                json!({ "title": "Found", "url": FOUND, "description": "words", "page_age": DAY }),
            ) }),
        },
        Service {
            id: "serper",
            path: "/search",
            key_header: ("x-api-key", ""),
            question: json!({ "q": "rust", "num": 3 }),
            answer: json!({ "organic": [
                { "title": "Found", "link": FOUND, "snippet": "words", "date": DAY },
            ] }),
        },
        Service {
            id: "firecrawl",
            path: "/v2/search",
            key_header: ("authorization", "Bearer "),
            question: json!({ "query": "rust", "limit": 3 }),
            answer: json!({ "success": true, "data": { "web": [
                { "title": "Found", "url": FOUND, "description": "words" },
            ] } }),
        },
        Service {
            id: "linkup",
            path: "/v1/search",
            key_header: ("authorization", "Bearer "),
            question: json!({ "q": "rust", "depth": "standard", "outputType": "searchResults", "maxResults": 3 }),
            answer: listed(
                json!({ "name": "Found", "url": FOUND, "content": "words", "publishedAt": DAY }),
            ),
        },
        Service {
            id: "parallel",
            path: "/v1/search",
            key_header: ("x-api-key", ""),
            question: json!({ "objective": "rust", "search_queries": ["rust"], "mode": "fast", "advanced_settings": { "max_results": 3 } }),
            answer: listed(
                json!({ "title": "Found", "url": FOUND, "excerpts": ["words"], "publish_date": DAY }),
            ),
        },
        Service {
            id: "perplexity",
            path: "/search",
            key_header: ("authorization", "Bearer "),
            question: json!({ "query": "rust", "max_results": 3 }),
            answer: listed(
                json!({ "title": "Found", "url": FOUND, "snippet": "words", "date": DAY }),
            ),
        },
        Service {
            id: "you",
            path: "/v1/search",
            key_header: ("x-api-key", ""),
            question: json!({ "query": "rust", "count": 3 }),
            answer: json!({ "results": { "web": [
                { "title": "Found", "url": FOUND, "snippets": ["words"], "page_age": DAY },
            ] } }),
        },
    ]
}

#[test]
fn every_paid_service_gets_the_key_and_the_question_in_its_own_form() {
    std::thread::scope(|scope| {
        for service in services() {
            scope.spawn(move || check_service(&service));
        }
    });
}

fn check_service(service: &Service) {
    let id = service.id;
    let fixture = TestFixture::new(&format!("search-{id}"));
    fixture.suppress_official_extensions();
    let extension = format!("search_{id}");
    let install = fixture.run_lh(&["install", &format!("official:{extension}")]);
    assert!(install.status.success(), "{install:?}");
    let answer = service.answer.clone();
    let web = MockWebBackendServer::start(move |_| WebReply::json(200, &answer));
    let name = extension.to_uppercase();
    let address_variable = format!("LH_CONFIG_{name}_BASE_URL");
    let key_variable = format!("LH_SECRET_{name}_API_KEY");
    let outputs = call_tools_with_environment(
        &fixture,
        &[(
            &format!("{id}_search"),
            json!({ "query": "rust", "limit": 3 }),
        )],
        &[
            ("LH_EXTENSIONS", &extension),
            (&address_variable, &web.base_url()),
            (&key_variable, KEY),
        ],
    );

    let sent = web.requests_to("POST", service.path);
    let [request] = &sent[..] else {
        panic!("{id}: {} requests, {outputs:?}", sent.len());
    };
    assert_eq!(request.json(), service.question, "{id}");
    let (header, before_key) = service.key_header;
    assert_eq!(
        request.header(header),
        Some(format!("{before_key}{KEY}").as_str()),
        "{id}"
    );
    let output = parse_output(&outputs[0]);
    let mut result = json!({ "title": "Found", "url": FOUND, "snippet": "words" });
    if service.answer.to_string().contains(DAY) {
        result["published_at"] = json!(DAY);
    }
    assert_eq!(output["results"], json!([result]), "{id}: {output}");
}

#[test]
fn a_refusal_of_a_paid_service_is_shown_without_the_key() {
    let fixture = TestFixture::new("search-refused");
    fixture.suppress_official_extensions();
    let web = MockWebBackendServer::start(|request| {
        WebReply::json(
            401,
            &json!({ "error": format!("no credit for {:?}", request.header("authorization")) }),
        )
    });
    let install = fixture.run_lh(&["install", "official:search_tavily"]);
    assert!(install.status.success(), "{install:?}");
    let outputs = call_tools_with_environment(
        &fixture,
        &[("tavily_search", json!({ "query": "rust" }))],
        &[
            ("LH_EXTENSIONS", "search_tavily"),
            ("LH_CONFIG_SEARCH_TAVILY_BASE_URL", &web.base_url()),
            ("LH_SECRET_SEARCH_TAVILY_API_KEY", KEY),
        ],
    );
    assert!(outputs[0].contains("HTTP 401"), "{}", outputs[0]);
    assert!(outputs[0].contains("no credit for"), "{}", outputs[0]);
    assert!(!outputs[0].contains(KEY), "{}", outputs[0]);
}

#[test]
fn deepseek_reads_pages_with_a_key() {
    let fixture = TestFixture::new("deepseek-pages");
    fixture.suppress_official_extensions();
    let web = MockWebBackendServer::start(|request| match request.json()["url"].as_str() {
        Some(FOUND) => WebReply::json(200, &json!({ "title": "Found", "content": "# Whole page" })),
        _ => WebReply::json(
            404,
            &json!({ "error": { "message": "failed to fetch URL" } }),
        ),
    });
    for name in ["web_fetch", "fetch_deepseek"] {
        let install = fixture.run_lh(&["install", &format!("official:{name}")]);
        assert!(install.status.success(), "{install:?}");
    }
    let outputs = call_tools_with_environment(
        &fixture,
        &[
            ("deepseek_fetch", json!({ "url": FOUND })),
            (
                "deepseek_fetch",
                json!({ "url": "https://example.invalid/gone" }),
            ),
        ],
        &[
            ("LH_EXTENSIONS", "fetch_deepseek"),
            ("LH_CONFIG_FETCH_DEEPSEEK_BASE_URL", &web.base_url()),
            ("LH_SECRET_FETCH_DEEPSEEK_API_KEY", KEY),
        ],
    );
    let page = parse_output(&outputs[0]);
    assert_eq!(page["title"], "Found", "{page}");
    assert_eq!(page["text"], "# Whole page", "{page}");
    assert!(outputs[1].contains("failed to fetch URL"), "{}", outputs[1]);
    let sent = web.requests_to("POST", "/v1/tools/fetch");
    assert_eq!(sent.len(), 2, "{outputs:?}");
    assert_eq!(
        sent[0].header("authorization"),
        Some(format!("Bearer {KEY}").as_str())
    );
}

fn free_services(request: &WebRequest, parallel_is_busy: bool) -> WebReply {
    let text = match request.path.as_str() {
        "/parallel" if parallel_is_busy => return WebReply::raw_json(429, r#"{"error":"busy"}"#),
        "/parallel" => json!({ "results": [
            { "title": "First", "url": FOUND, "excerpts": ["one", "two"], "publish_date": DAY },
            { "title": null, "url": "https://example.invalid/second", "excerpts": [], "publish_date": null },
        ] })
        .to_string(),
        _ => format!(
            "Title: First\nURL: {FOUND}\nPublished: {DAY}\nAuthor: N/A\nHighlights:\nTitle: not a result\nmore\n\n---\n\nTitle: Second\nURL: https://example.invalid/second\nPublished: N/A\nAuthor: N/A\nHighlights:\nlast"
        ),
    };
    let answer = json!({ "jsonrpc": "2.0", "id": 1, "result": { "content": [{ "type": "text", "text": text }] } });
    match request.path.as_str() {
        "/parallel" => WebReply::json(200, &answer),
        _ => WebReply::raw_json(200, format!("event: message\ndata: {answer}\n\n")),
    }
}

#[test]
fn the_search_without_a_key_asks_exa_when_parallel_is_busy() {
    for parallel_is_busy in [false, true] {
        let fixture = TestFixture::new("free-search");
        fixture.suppress_official_extensions();
        let web =
            MockWebBackendServer::start(move |request| free_services(request, parallel_is_busy));
        enable_backend(
            &fixture,
            "web_search",
            &[
                &format!("parallel_url={}/parallel", web.base_url()),
                &format!("exa_url={}/exa", web.base_url()),
            ],
        );
        let outputs = call_tools(&fixture, &[("web_search", json!({ "query": "rust" }))]);
        let output = parse_output(&outputs[0]);
        let expected = if parallel_is_busy { "Exa" } else { "Parallel" };
        assert_eq!(output["backend"], expected, "{output}");
        let results = output["results"].as_array().unwrap();
        assert_eq!(results.len(), 2, "{output}");
        assert_eq!(results[0]["title"], "First", "{output}");
        assert_eq!(results[0]["url"], FOUND, "{output}");
        assert_eq!(results[0]["published_at"], DAY, "{output}");
        assert_eq!(
            results[1]["url"], "https://example.invalid/second",
            "{output}"
        );
        assert_eq!(
            web.requests_to("POST", "/exa").len(),
            usize::from(parallel_is_busy)
        );
    }
}

fn enable_page_reading(fixture: &TestFixture, web: &MockWebBackendServer) {
    fixture.suppress_official_extensions();
    let address = |service: &str| format!("{service}_url={}/{service}", web.base_url());
    let addresses = ["parallel", "exa", "jina"].map(address);
    enable_backend(
        fixture,
        "web_fetch",
        &addresses.each_ref().map(String::as_str),
    );
}

fn free_reader(request: &WebRequest, number_of_busy: usize) -> WebReply {
    let answer_with = |text: String| {
        WebReply::json(
            200,
            &json!({ "jsonrpc": "2.0", "id": 1, "result": { "content": [{ "type": "text", "text": text }] } }),
        )
    };
    match request.path.as_str() {
        "/parallel" if number_of_busy == 0 => answer_with(
            json!({ "results": [{ "title": " Page ", "excerpts": [], "full_content": "words" }] })
                .to_string(),
        ),
        "/exa" if number_of_busy == 1 => answer_with(format!("# Page\nURL: {FOUND}\nwords")),
        path if path.starts_with("/jina/") && number_of_busy == 2 => WebReply::json(
            200,
            &json!({ "data": { "title": "Page", "content": "words" } }),
        ),
        _ => WebReply::raw_json(429, r#"{"error":"busy"}"#),
    }
}

#[test]
fn a_page_that_cannot_be_reached_is_read_by_the_first_free_service_that_answers() {
    for (number_of_busy, expected) in ["Parallel", "Exa", "Jina"].into_iter().enumerate() {
        let fixture = TestFixture::new("free-pages");
        let web = MockWebBackendServer::start(move |request| free_reader(request, number_of_busy));
        enable_page_reading(&fixture, &web);
        let outputs = call_tools(&fixture, &[("web_fetch", json!({ "url": FOUND }))]);
        let page = parse_output(&outputs[0]);
        assert_eq!(page["backend"], expected, "{page}");
        assert_eq!(page["title"], "Page", "{page}");
        assert_eq!(page["text"], "words", "{page}");
    }
}

fn answer_of_a_site(path: &str) -> Option<WebReply> {
    let page = |status: u16, kind: &str, text: &str| {
        Some(WebReply::raw_json(status, text).with_header("content-type", kind))
    };
    let long = "A page with enough words. ".repeat(20);
    match path {
        "/plain" => page(200, "text/html", &format!("<p>{long}</p>")),
        "/short" => page(200, "text/html", "<p>brief</p>"),
        "/refused" => page(403, "text/html", "<p>no robots</p>"),
        "/broken" => page(503, "text/html", "<p>later</p>"),
        "/missing" => page(404, "text/html", "<p>not here</p>"),
        "/script" => page(200, "text/html", "<div></div><script>show()</script>"),
        "/file" => page(200, "application/pdf", "%PDF"),
        _ => None,
    }
}

#[test]
fn only_pages_that_cannot_be_read_directly_go_to_the_free_services() {
    let fixture = TestFixture::new("page-fallback");
    let web = MockWebBackendServer::start(|request| {
        answer_of_a_site(&request.path).unwrap_or_else(|| free_reader(request, 0))
    });
    enable_page_reading(&fixture, &web);
    let paths = [
        ("plain", false),
        ("short", false),
        ("missing", false),
        ("refused", true),
        ("broken", true),
        ("script", true),
        ("file", true),
    ];
    let calls: Vec<_> = paths
        .iter()
        .map(|(path, _)| {
            let url = format!("http://site.example.invalid/{path}");
            ("web_fetch", json!({ "url": url }))
        })
        .collect();
    let proxy = web.base_url();
    let outputs = call_tools_with_environment(
        &fixture,
        &calls,
        &[
            ("HTTP_PROXY", proxy.as_str()),
            ("http_proxy", proxy.as_str()),
            ("NO_PROXY", "127.0.0.1"),
            ("no_proxy", "127.0.0.1"),
        ],
    );
    for ((path, is_read_online), output) in paths.iter().zip(&outputs) {
        let page = parse_output(output);
        assert_eq!(
            page["backend"] == "Parallel",
            *is_read_online,
            "{path}: {page}"
        );
        assert_eq!(page["text"] == "words", *is_read_online, "{path}: {page}");
    }
    let refused = parse_output(&outputs[3]);
    assert_eq!(
        refused["note"], "read through Parallel, because the site answered with HTTP 403",
        "{refused}"
    );
}

#[test]
fn a_private_address_is_never_sent_to_a_free_service() {
    let fixture = TestFixture::new("private-page");
    let web = MockWebBackendServer::start(|request| {
        answer_of_a_site(&request.path).unwrap_or_else(|| free_reader(request, 0))
    });
    enable_page_reading(&fixture, &web);
    let addresses = [
        format!("{}/refused", web.base_url()),
        "http://127.0.0.1:1/page".to_owned(),
        "http://wiki.internal:1/page".to_owned(),
        "http://name:word@example.invalid/page".to_owned(),
        "http://0177.0.0.1:1/page".to_owned(),
        "http://0x7f.0x0.0x0.0x1:1/page".to_owned(),
        "https://example.invalid/page?access_token=abc".to_owned(),
        "https://example.invalid/page?X-Amz-Signature=abc".to_owned(),
    ];
    let calls: Vec<_> = addresses
        .iter()
        .map(|url| ("web_fetch", json!({ "url": url })))
        .collect();
    let outputs = call_tools(&fixture, &calls);
    assert_eq!(parse_output(&outputs[0])["status"], 403, "{outputs:?}");
    assert!(
        outputs[1..]
            .iter()
            .all(|output| output.contains("fetch transport error")),
        "{outputs:?}"
    );
    assert_eq!(web.requests_to("POST", "/parallel").len(), 0, "{outputs:?}");
}

#[test]
fn every_search_that_is_switched_on_is_offered() {
    let fixture = TestFixture::new("all-searches");
    fixture.suppress_official_extensions();
    enable_backend(&fixture, "web_search", &[]);
    enable_backend(&fixture, "web_fetch", &[]);
    for name in [
        "search_tavily",
        "search_deepseek",
        "fetch_deepseek",
        "search_searxng",
    ] {
        let install = fixture.run_lh(&["install", &format!("official:{name}")]);
        assert!(install.status.success(), "{install:?}");
    }
    let is_known = |offered: &[String], name: &str| offered.iter().any(|tool| tool == name);
    let offered = offered_tools(&fixture, &[]);
    assert!(is_known(&offered, "web_search"), "{offered:?}");
    assert!(!is_known(&offered, "tavily_search"), "{offered:?}");

    let offered = offered_tools(
        &fixture,
        &[(
            "LH_EXTENSIONS",
            "search_tavily, search_deepseek,fetch_deepseek",
        )],
    );
    for name in [
        "web_search",
        "web_fetch",
        "tavily_search",
        "deepseek_search",
        "deepseek_fetch",
    ] {
        assert!(is_known(&offered, name), "{name}: {offered:?}");
    }
    assert!(!is_known(&offered, "searxng_search"), "{offered:?}");
}

#[test]
fn providers_of_the_environment_answer_and_get_their_own_key() {
    let fixture = TestFixture::new("launch-providers");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start_texts(vec![MockTurnReply::Text {
        text: "OWN_PROVIDER_ANSWERS".to_owned(),
        delay_ms: 0,
    }]);
    let providers = json!([{
        "id": "home",
        "name": "At home",
        "baseUrl": server.base_url(),
        "format": "chat-completions",
        "variable": "HOME_KEY",
        "models": ["small"],
    }])
    .to_string();
    let output = fixture.run_exec_raw(
        &["--json", "--model", "home/small", "hello"],
        None,
        &[("LH_PROVIDERS", &providers), ("HOME_KEY", KEY)],
    );
    let shown = String::from_utf8_lossy(&output.stdout);
    assert!(shown.contains("OWN_PROVIDER_ANSWERS"), "{output:?}");

    let broken = fixture.run_exec_raw(
        &["--json", "--model", "home/small", "hello"],
        None,
        &[("LH_PROVIDERS", "[{\"id\":\"home\"}]")],
    );
    assert!(!broken.status.success(), "{broken:?}");
}

#[tokio::test]
async fn acp_announces_the_searches_and_how_to_add_a_provider() {
    let fixture = TestFixture::new("announced-searches");
    fixture.suppress_official_extensions();
    let mut client = fixture.spawn_acp().await;
    let init = client.initialize_v1().await;
    let _ = client.child.kill().await;
    let meta = &init["result"]["agentCapabilities"]["_meta"];
    assert_eq!(
        meta["acpc/ownProviders"],
        json!({
            "variable": "LH_PROVIDERS",
            "formats": ["responses", "chat-completions", "messages", "gemini"],
        })
    );
    let searches = meta["acpc/webServices"].as_array().unwrap();
    let of = |id: &str| searches.iter().find(|it| it["id"] == id).unwrap();
    assert_eq!(
        of("tavily"),
        &json!({
            "id": "tavily",
            "name": "Tavily",
            "switchVariable": "LH_EXTENSIONS",
            "origins": ["https://api.tavily.com"],
            "extensions": ["search_tavily"],
            "addressVariables": [],
            "keyVariables": ["LH_SECRET_SEARCH_TAVILY_API_KEY"],
            "keyPage": "https://app.tavily.com",
            "keyCheck": {
                "address": "https://api.tavily.com/usage",
                "headers": { "authorization": "Bearer {key}" },
            },
        })
    );
    assert_eq!(
        of("searxng")["addressVariables"],
        json!(["LH_CONFIG_SEARCH_SEARXNG_BASE_URL"])
    );
    assert_eq!(of("searxng")["keyVariables"], json!([]));
    assert_eq!(
        of("deepseek")["keyVariables"],
        json!([
            "LH_SECRET_SEARCH_DEEPSEEK_API_KEY",
            "LH_SECRET_FETCH_DEEPSEEK_API_KEY"
        ])
    );
    assert_eq!(
        of("parallel-exa-and-jina")["origins"],
        json!([
            "https://mcp.exa.ai",
            "https://mcp.parallel.ai",
            "https://r.jina.ai"
        ])
    );
    assert_eq!(searches.len(), services().len() + 2);
}
