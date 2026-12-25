use lh_e2e::fixtures::{TestFixture, wait_for_project_config_value};
use lh_e2e::pty::{Pty, text_position, wait_for, wait_for_screen};

use super::configured_fixture;

const MANIFEST: &str = r#"name = "mockconf"
version = "0.2.0"
description = "Mock extension with a required field"
entry = "main.lua"
kinds = ["tool"]

[[config]]
name = "flag"
type = "bool"
default = "false"
description = "A boolean flag"

[[config]]
name = "limit"
type = "integer"
default = "5"
min = 1
max = 10
description = "A bounded number"

[[config]]
name = "endpoint"
type = "string"
required = true
description = "A required endpoint"
"#;

const TOOL: &str = r#"local schema = { type = "object" }
register_tool("mock_only", "Mock only", schema, function(args) return { scope = "web", exhaustive = false, results = {} } end, "web_search")
"#;

fn fixture_with_enabled_extension(tag: &str) -> TestFixture {
    let fixture = configured_fixture(tag);
    let source = fixture.write_extension("mock-required-ext", MANIFEST, TOOL);
    fixture.install_extension(&source, Some("mockconf"));
    assert_eq!(status_line(&fixture), "[on] [needs-config]");
    fixture
}

fn status_line(fixture: &TestFixture) -> String {
    let output = fixture.run_lh(&["ext", "config", "mockconf"]);
    let text = String::from_utf8(output.stdout).unwrap();
    let heading = text.lines().next().unwrap_or_default();
    ["[on]", "[off]", "[needs-config]"]
        .into_iter()
        .filter(|badge| heading.contains(badge))
        .collect::<Vec<_>>()
        .join(" ")
}

fn open_extension_rows(fixture: &TestFixture) -> Pty {
    let mut pty = fixture.spawn_tui(120, 35);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "Model + effort cascade");
    for _ in 0..4 {
        pty.write("\t").unwrap();
    }
    wait_for(&mut pty, "mockconf");
    pty.write("\x1b[C").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| text_position(screen, "● active").is_some_and(|(x, _)| x > 24),
        "extensions body",
    );
    pty.write("\x1b[B").unwrap();
    pty.write("\x1b[B").unwrap();
    pty
}

fn open_drawer(pty: &mut Pty) {
    pty.write("\r").unwrap();
    wait_for(pty, "required field endpoint is not configured");
}

#[test]
fn leaving_extension_settings_unchanged_keeps_the_extension_enabled() {
    let fixture = fixture_with_enabled_extension("config-drawer-unchanged");
    let mut pty = open_extension_rows(&fixture);
    open_drawer(&mut pty);
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Add your own extension");

    open_drawer(&mut pty);
    pty.write("\x1b[B\r").unwrap();
    pty.write("\x1b").unwrap();
    wait_for_project_config_value(&fixture, "ext.mockconf.flag", Some("true"));
    let applied = wait_for(&mut pty, "applied mockconf");
    assert!(!applied.contains("kept disabled"), "{applied}");
    drop(pty);
    assert_eq!(status_line(&fixture), "[on] [needs-config]");
}

#[test]
fn rejected_number_is_reported_and_keeps_the_extension_enabled() {
    let fixture = fixture_with_enabled_extension("config-drawer-rejected");
    let mut pty = open_extension_rows(&fixture);
    open_drawer(&mut pty);
    pty.write("\x1b[B\x1b[B\r").unwrap();
    pty.write("99\r").unwrap();
    wait_for(&mut pty, "above maximum 10");
    pty.write("\x1b").unwrap();
    wait_for(
        &mut pty,
        "mockconf.limit not saved: value 599 is above maximum 10",
    );
    drop(pty);
    assert_eq!(status_line(&fixture), "[on] [needs-config]");
    assert_eq!(fixture.project_config_value("ext.mockconf.limit"), None);
}
