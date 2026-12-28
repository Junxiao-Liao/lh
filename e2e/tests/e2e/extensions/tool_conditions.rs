use lh_e2e::fixtures::{MockWebBackendServer, TestFixture, WebReply};
use serde_json::json;

use super::backend_support::{call_tools, enable_backend, offered_tools, parse_output};

fn configure(fixture: &TestFixture, setting: &str) {
    let output = fixture.run_lh(&["ext", "config", "fetch_firecrawl", "--set", setting]);
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn firecrawl_search_is_offered_only_while_enable_search_is_on() {
    let fixture = TestFixture::new("firecrawl-search");
    let web = MockWebBackendServer::start(|request| match request.path.as_str() {
        "/v1/search" => WebReply::json(
            200,
            &json!({
                "success": true,
                "data": [{
                    "url": "https://example.invalid/found",
                    "title": "Found",
                    "description": "search description"
                }]
            }),
        ),
        _ => WebReply::json(404, &json!({ "error": "not found" })),
    });
    enable_backend(
        &fixture,
        "fetch_firecrawl",
        &[&format!("base_url={}", web.base_url())],
    );
    let tools = offered_tools(&fixture, &[]);
    assert!(tools.iter().any(|tool| tool == "firecrawl_fetch"));
    assert!(
        !tools.iter().any(|tool| tool == "firecrawl_search"),
        "{tools:?}"
    );

    configure(&fixture, "enable_search=true");
    let outputs = call_tools(
        &fixture,
        &[("firecrawl_search", json!({ "query": "found", "limit": 3 }))],
    );
    assert_eq!(
        parse_output(&outputs[0])["results"],
        json!([{
            "url": "https://example.invalid/found",
            "title": "Found",
            "snippet": "search description"
        }])
    );
    assert_eq!(
        web.requests_to("POST", "/v1/search")[0].json(),
        json!({ "query": "found", "limit": 3 })
    );

    configure(&fixture, "enable_search=false");
    let tools = offered_tools(&fixture, &[]);
    assert!(
        !tools.iter().any(|tool| tool == "firecrawl_search"),
        "{tools:?}"
    );
}

#[test]
fn tool_condition_on_an_undeclared_config_key_is_reported_by_verify() {
    let fixture = TestFixture::new("tool-condition-key");
    let source = fixture.write_extension(
        "conditional",
        "name = \"conditional\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n\n[[config]]\nname = \"mode\"\ntype = \"string\"\ndefault = \"a\"\n",
        r#"register_tool("conditional_tool", "Conditional", { type = "object" }, function() return "ok" end, { enabled_when = { mod = "a" } })"#,
    );
    let verify = fixture.run_lh(&["ext", "verify", source.to_str().unwrap()]);
    let stderr = String::from_utf8_lossy(&verify.stderr);
    assert!(!verify.status.success(), "{stderr}");
    assert!(stderr.contains("undeclared config key mod"), "{stderr}");
}

#[test]
fn a_wrong_registration_is_explained_by_verify() {
    let fixture = TestFixture::new("wrong-registration");
    let source = fixture.write_extension(
        "wrong",
        "name = \"wrong\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n",
        r#"register_tool({ name = "wrong_tool" }, function() return "ok" end)"#,
    );
    let verify = fixture.run_lh(&["ext", "verify", source.to_str().unwrap()]);
    let stderr = String::from_utf8_lossy(&verify.stderr);
    assert!(!verify.status.success(), "{stderr}");
    assert!(
        stderr.contains("bad argument #1") && stderr.contains("expected string"),
        "{stderr}"
    );
}
