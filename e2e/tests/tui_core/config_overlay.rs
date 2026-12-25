use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::wait_for_project_config_value;
use lh_e2e::pty::{focused_pane_column, line_containing, wait_for, wait_for_screen};

use super::configured_fixture;

#[test]
fn config_opens_through_completion_and_routes_to_deep_research() {
    let fixture = configured_fixture("config-pages");
    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Quick Start");
    pty.write("/conf").unwrap();
    wait_for_screen(
        &mut pty,
        |s| s.contains("Commands") && s.contains("/config"),
        "slash popup /config",
    );
    pty.write("\t").unwrap();
    wait_for_screen(
        &mut pty,
        |s| !s.contains("Commands") && s.contains("/config"),
        "Tab /config",
    );
    pty.write("\r").unwrap();
    let hub = wait_for(&mut pty, "› config");
    assert!(
        hub.contains('┏') && hub.contains("tab sections") && hub.contains("enter open"),
        "{hub}"
    );
    for (page, value) in [
        ("Models", "m1"),
        ("Approvals", "manual"),
        ("Editing", "exact"),
        ("Appearance", "auto"),
    ] {
        assert!(
            line_containing(&hub, page).is_some_and(|line| line.contains(value)),
            "{page} {value}: {hub}"
        );
    }

    pty.write("\t").unwrap();
    assert!(wait_for(&mut pty, "Permission mode").contains("Approvals"));
    pty.write("\x1b").unwrap();
    let hub = wait_for(&mut pty, "Appearance");
    assert!(line_containing(&hub, "Approvals").is_some_and(|l| l.contains('▶')));

    pty.write("\x1b[A\r").unwrap();
    let models = wait_for(&mut pty, "API format");
    assert!(
        models.contains("Primary")
            && !models.contains("enter select")
            && !models.contains("Edit apply")
    );
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Appearance");
    pty.write("\x1b[B\x1b[B\x1b[B\r").unwrap();
    let dr = wait_for(&mut pty, "Parallel scouts");
    assert!(dr.contains("Web Search Tools") && dr.contains("Web Fetch Tools"));
    for absent in [
        "Subagents",
        "DynamicWorkflows",
        "Automation",
        "Custom search CSV",
        "Custom fetch CSV",
    ] {
        assert!(!dr.contains(absent));
    }
}

#[test]
fn config_choice_rows_step_inline_and_open_inline_dropdown() {
    let fixture = configured_fixture("config-choice-inline");
    let mut pty = fixture.spawn_tui(120, 34);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "API format");
    for _ in 0..3 {
        pty.write("\t").unwrap();
    }
    let page = wait_for_screen(
        &mut pty,
        |s| s.contains("Default depth") && s.contains("‹ standard"),
        "default depth row",
    );
    assert!(page.contains("‹ standard ▾ ›") && !page.contains("enter select"));
    pty.write("\x1b[C").unwrap();
    wait_for_screen(
        &mut pty,
        |s| focused_pane_column(s).is_some_and(|x| x > 20),
        "focus body",
    );
    pty.write("\x1b[C").unwrap();
    wait_for(&mut pty, "‹ deep ▾ ›");
    wait_for_project_config_value(&fixture, "deep_research.default_depth", Some("deep"));
    pty.write("\x1b[D").unwrap();
    wait_for(&mut pty, "‹ standard ▾ ›");
    wait_for_project_config_value(&fixture, "deep_research.default_depth", Some("standard"));
    pty.write("\r").unwrap();
    assert!(
        wait_for_screen(
            &mut pty,
            |s| {
                s.contains("● standard") && s.contains("very_deep") && s.contains("enter select")
            },
            "dropdown"
        )
        .contains("quick")
    );
    pty.write("\x1b[B\x1b[B\r").unwrap();
    wait_for(&mut pty, "‹ very_deep ▾ ›");
    wait_for_project_config_value(&fixture, "deep_research.default_depth", Some("very_deep"));
}

#[test]
fn config_deep_research_tool_selection_and_shadowed_global_override() {
    let fixture = configured_fixture("config-dr-tools");
    fixture.install_mock_web_tools();
    let mut pty = fixture.spawn_tui(80, 34);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "› config");
    pty.write("\x1b[B\x1b[B\x1b[B\r").unwrap();
    let dr = wait_for(&mut pty, "Parallel scouts");
    assert!(
        dr.contains("mock_search")
            && dr.contains("mock_fetch")
            && dr.contains("All installed (default)")
    );
    pty.write("\x1b[B\x1b[B\x1b[B\x1b[B\r").unwrap();
    wait_for_project_config_value(&fixture, "deep_research.search_tools", Some("none"));
    assert!(wait_for(&mut pty, "Disabled (0 tools)").contains("○ off"));
    pty.write("\x1b[A\r").unwrap();
    wait_for_project_config_value(&fixture, "deep_research.search_tools", None);
    assert!(wait_for(&mut pty, "All installed (default)").contains("✓ on (default)"));
    drop(pty);

    let shadowed = configured_fixture("config-dr-shadowed");
    shadowed.install_mock_web_tools();
    shadowed.configure_scoped_value("deep_research.search_tools", "none", WriteScope::Global);
    shadowed.configure_key("deep_research.search_tools", "none");
    let mut sp = shadowed.spawn_tui(80, 34);
    wait_for(&mut sp, "Quick Start");
    sp.write("/config\r").unwrap();
    wait_for(&mut sp, "› config");
    sp.write("\x1b[B\x1b[B\x1b[B\r").unwrap();
    wait_for(&mut sp, "Parallel scouts");
    sp.write("\x1b[B\x1b[B\x1b[B\r").unwrap();
    wait_for_project_config_value(&shadowed, "deep_research.search_tools", Some("*"));
    assert!(wait_for(&mut sp, "All installed").contains("✓ on"));
}
