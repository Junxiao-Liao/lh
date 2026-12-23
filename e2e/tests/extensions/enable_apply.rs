use std::fs;

use lh_e2e::fixtures::{DEFAULT_ENABLED_OFFICIAL, OPT_IN_OFFICIAL, TestFixture};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, request_tool_names};
use serde_json::json;

#[test]
fn default_official_install_enables_only_defaults_and_gates_opt_in_backends() {
    let fixture = TestFixture::new("ext-enable-apply");
    let install = fixture.run_lh(&["install", "official"]);
    assert!(
        install.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&install.stderr)
    );

    let list = fixture.run_lh(&["list"]);
    let listed = String::from_utf8_lossy(&list.stdout);
    for name in DEFAULT_ENABLED_OFFICIAL {
        assert!(
            listed
                .lines()
                .any(|l| l.contains(name) && l.contains("[on]")),
            "expected {name} [on] in:\n{listed}"
        );
    }
    for name in OPT_IN_OFFICIAL {
        assert!(
            listed.lines().any(|l| {
                l.contains(name)
                    && (l.contains("[off]") || l.contains("[needs-config]"))
                    && !l.contains("[on]")
            }),
            "expected {name} [off] or [needs-config] in:\n{listed}"
        );
    }

    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "defaults only".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.run_exec(&["--json", "list available tools"]);
    let tool_names = request_tool_names(&server.captured_json_requests()[0]);
    for forbidden in [
        "searxng_search",
        "firecrawl_fetch",
        "openserp_search",
        "ddgs_search",
        "trafilatura_fetch",
        "scrapling_fetch",
        "crawl4ai_fetch",
        "searxncrawl_search",
        "searcharvester_search",
    ] {
        assert!(
            !tool_names.iter().any(|t| t == forbidden),
            "opt-in tool {forbidden} leaked: {tool_names:?}"
        );
    }

    let missing_url = fixture.run_lh(&["ext", "enable", "search_searxng"]);
    assert!(!missing_url.status.success());
    assert!(String::from_utf8_lossy(&missing_url.stderr).contains("cannot enable search_searxng"));

    let enabled = fixture.run_lh(&[
        "ext",
        "enable",
        "search_searxng",
        "--set",
        "base_url=http://127.0.0.1:18080",
    ]);
    assert!(
        enabled.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&enabled.stderr)
    );
    let shown = fixture.run_lh(&["ext", "config", "search_searxng"]);
    assert!(shown.status.success());
    assert!(String::from_utf8_lossy(&shown.stdout).contains("http://127.0.0.1:18080"));
    assert!(
        fixture
            .run_lh(&["ext", "disable", "search_searxng"])
            .status
            .success()
    );
    assert!(
        fixture
            .run_lh(&["ext", "config", "search_searxng", "--unset", "base_url"])
            .status
            .success()
    );
}

#[test]
fn ext_mcp_crud_and_import_manage_server_definitions() {
    let fixture = TestFixture::new("ext-mcp-crud");
    assert!(
        String::from_utf8_lossy(&fixture.run_lh(&["ext", "mcp", "list"]).stdout)
            .contains("no MCP servers configured")
    );

    let add_http = fixture.run_lh(&[
        "ext",
        "mcp",
        "add",
        "docs",
        "--url",
        "http://127.0.0.1:9999/mcp",
        "--project",
    ]);
    assert!(
        add_http.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&add_http.stderr)
    );
    let listed =
        String::from_utf8_lossy(&fixture.run_lh(&["ext", "mcp", "list"]).stdout).into_owned();
    assert!(listed.contains("docs [on] (http, project)"));

    assert!(
        fixture
            .run_lh(&["ext", "mcp", "disable", "docs", "--project"])
            .status
            .success()
    );
    assert!(
        String::from_utf8_lossy(&fixture.run_lh(&["ext", "mcp", "list"]).stdout)
            .contains("docs [off]")
    );
    assert!(
        fixture
            .run_lh(&["ext", "mcp", "enable", "docs", "--project"])
            .status
            .success()
    );
    assert!(
        fixture
            .run_lh(&["ext", "mcp", "remove", "docs", "--project"])
            .status
            .success()
    );

    let import_file = fixture.base.join("mcp.json");
    fs::write(
        &import_file,
        json!({ "mcpServers": { "imported_http": { "url": "http://127.0.0.1:9876/mcp" } } })
            .to_string(),
    )
    .unwrap();
    let imported = fixture.run_lh(&["ext", "mcp", "import", import_file.to_str().unwrap()]);
    assert!(
        imported.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&imported.stderr)
    );
    assert!(
        String::from_utf8_lossy(&fixture.run_lh(&["ext", "mcp", "list"]).stdout)
            .contains("imported_http [on] (http, global)")
    );
}
