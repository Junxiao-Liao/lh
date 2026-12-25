use std::path::Path;

use lh_e2e::fixtures::{MockOutputCommand, TestFixture};
use serde_json::json;

use super::backend_support::{
    call_tools, call_tools_with_environment, enable_backend, parse_output,
};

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

const PAGE_MARKDOWN: &str = "# Example 🚀\n\nPage body from scrapling";

fn assert_scrapling_page(output: &str, mode: &str) {
    let page = parse_output(output);
    assert_eq!(page["text"], PAGE_MARKDOWN, "{output}");
    assert_eq!(page["mode"], mode, "{output}");
    assert_eq!(page["final_url"], "https://example.invalid/page");
}

#[test]
fn scrapling_fetch_reads_the_page_from_the_output_file() {
    let fixture = TestFixture::new("scrapling-page");
    let mock = MockOutputCommand::write(
        &fixture.root.join("scrapling"),
        "INFO: Content successfully saved",
        Some(PAGE_MARKDOWN),
    );
    enable_backend(
        &fixture,
        "fetch_scrapling",
        &[&format!("command={}", mock.command), "headless=false"],
    );
    let page = "https://example.invalid/page";
    let outputs = call_tools(&fixture, &[("scrapling_fetch", json!({ "url": page }))]);
    assert_scrapling_page(&outputs[0], "get");
    let arguments = mock.arguments();
    assert_eq!(arguments[..3], ["extract", "get", page], "{arguments:?}");
    assert!(arguments[3].ends_with(".md"), "{arguments:?}");
    assert_eq!(arguments.len(), 4, "{arguments:?}");
    assert!(!Path::new(&arguments[3]).exists(), "{arguments:?}");

    fixture.configure_key("ext.fetch_scrapling.mode", "stealthy-fetch");
    let outputs = call_tools(&fixture, &[("scrapling_fetch", json!({ "url": page }))]);
    assert_scrapling_page(&outputs[0], "fetch");
    let arguments = mock.arguments();
    assert_eq!(arguments[..3], ["extract", "fetch", page], "{arguments:?}");
    assert_eq!(arguments[4..], ["--no-headless"], "{arguments:?}");
}

#[cfg(unix)]
#[test]
fn scrapling_default_command_installs_the_extra_that_provides_extract() {
    use std::{fs, os::unix::fs::PermissionsExt as _};

    let fixture = TestFixture::new("scrapling-default");
    let programs = fixture.root.join("programs");
    let mock = MockOutputCommand::write(&programs, "", Some(PAGE_MARKDOWN));
    let program = programs.join("uvx");
    fs::write(
        &program,
        format!("#!/bin/sh\nexec {} \"$@\"\n", mock.command),
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    enable_backend(&fixture, "fetch_scrapling", &[]);
    let search_path = format!(
        "{}:{}",
        programs.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let outputs = call_tools_with_environment(
        &fixture,
        &[(
            "scrapling_fetch",
            json!({ "url": "https://example.invalid/page" }),
        )],
        &[("PATH", &search_path)],
    );
    assert_scrapling_page(&outputs[0], "get");
    assert_eq!(
        mock.arguments()[..4],
        ["--from", "scrapling[shell]", "scrapling", "extract"]
    );
}
