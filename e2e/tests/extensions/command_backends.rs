use std::path::Path;

use lh_e2e::fixtures::{MockOutputCommand, TestFixture};
use serde_json::json;

use super::backend_support::{call_tools, enable_backend, parse_output};

const DDGS_RESULTS: &str = r#"[
  {"title": "Rust 🚀", "href": "https://example.invalid/rust", "body": "A systems language"},
  {"title": "Cargo", "href": "https://example.invalid/cargo", "body": "The package manager"}
]"#;

pub(crate) fn enable_ddgs(
    fixture: &TestFixture,
    printed: &str,
    saved: Option<&str>,
) -> MockOutputCommand {
    let mock = MockOutputCommand::write(&fixture.root.join("ddgs"), printed, saved);
    enable_backend(
        fixture,
        "search_ddgs",
        &[&format!("command={}", mock.command)],
    );
    mock
}

fn argument_after<'a>(arguments: &'a [String], flag: &str) -> &'a str {
    arguments
        .iter()
        .skip_while(|argument| *argument != flag)
        .nth(1)
        .expect(flag)
}

#[test]
fn ddgs_search_returns_structured_results() {
    let fixture = TestFixture::new("ddgs-results");
    let mock = enable_ddgs(&fixture, "Installed 9 packages in 12ms", Some(DDGS_RESULTS));
    let outputs = call_tools(
        &fixture,
        &[("ddgs_search", json!({ "query": "rust lang", "limit": 2 }))],
    );

    assert_eq!(
        parse_output(&outputs[0])["results"],
        json!([
            { "title": "Rust 🚀", "url": "https://example.invalid/rust", "snippet": "A systems language" },
            { "title": "Cargo", "url": "https://example.invalid/cargo", "snippet": "The package manager" }
        ])
    );
    let arguments = mock.arguments();
    assert_eq!(arguments[0], "text", "{arguments:?}");
    assert_eq!(argument_after(&arguments, "-q"), "rust lang");
    assert_eq!(argument_after(&arguments, "-m"), "2");
    let results_file = Path::new(argument_after(&arguments, "-o"));
    assert!(results_file.is_absolute(), "{arguments:?}");
    assert!(!results_file.exists(), "{arguments:?}");
}

#[test]
fn ddgs_search_separates_no_results_from_a_failed_search() {
    let empty = TestFixture::new("ddgs-empty");
    enable_ddgs(&empty, "DDGSException: No results found.", None);
    let outputs = call_tools(&empty, &[("ddgs_search", json!({ "query": "nothing" }))]);
    assert_eq!(parse_output(&outputs[0])["results"], json!([]));

    let limited = TestFixture::new("ddgs-limited");
    enable_ddgs(&limited, "RatelimitException: 202 Ratelimit", None);
    let outputs = call_tools(&limited, &[("ddgs_search", json!({ "query": "limited" }))]);
    assert!(outputs[0].contains("failed"), "{outputs:?}");
    assert!(outputs[0].contains("202 Ratelimit"), "{outputs:?}");
}
