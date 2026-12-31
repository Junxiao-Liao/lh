use lh_e2e::fixtures::wait_for_project_config_value;
use lh_e2e::pty::{focused_pane_column, line_containing, wait_for, wait_for_screen};

use super::configured_fixture;

#[test]
fn config_opens_through_completion_and_leads_to_its_pages() {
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
    assert!(!hub.contains("Deep Research"), "{hub}");

    pty.write("\t").unwrap();
    assert!(wait_for(&mut pty, "Approval mode").contains("Approvals"));
    pty.write("\x1b").unwrap();
    let hub = wait_for(&mut pty, "Appearance");
    assert!(line_containing(&hub, "Approvals").is_some_and(|l| l.contains('▶')));

    pty.write("\x1b[A\r").unwrap();
    let models = wait_for(&mut pty, "Agents at once");
    assert!(
        models.contains("Primary")
            && !models.contains("enter select")
            && !models.contains("Edit apply")
    );
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Appearance");
    pty.write("\x1b[B\x1b[B\x1b[B\r").unwrap();
    wait_for(&mut pty, "+ Add your own extension");
}

#[test]
fn config_choice_rows_step_inline_and_open_inline_dropdown() {
    let fixture = configured_fixture("config-choice-inline");
    let mut pty = fixture.spawn_tui(120, 34);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "API format");
    pty.write("\t\t").unwrap();
    let page = wait_for_screen(
        &mut pty,
        |s| s.contains("Editing mode") && s.contains("‹ exact"),
        "editing mode row",
    );
    assert!(page.contains("‹ exact ▾ ›") && !page.contains("enter select"));
    pty.write("\x1b[C").unwrap();
    wait_for_screen(
        &mut pty,
        |s| focused_pane_column(s).is_some_and(|x| x > 20),
        "focus body",
    );
    pty.write("\x1b[C").unwrap();
    wait_for(&mut pty, "‹ hashline ▾ ›");
    wait_for_project_config_value(&fixture, "edit.mode", Some("hashline"));
    pty.write("\x1b[D").unwrap();
    wait_for(&mut pty, "‹ exact ▾ ›");
    wait_for_project_config_value(&fixture, "edit.mode", Some("exact"));
    pty.write("\r").unwrap();
    assert!(
        wait_for_screen(
            &mut pty,
            |s| {
                s.contains("● exact") && s.contains("search_replace") && s.contains("enter select")
            },
            "dropdown"
        )
        .contains("hashline")
    );
    pty.write("\x1b[B\x1b[B\r").unwrap();
    wait_for(&mut pty, "‹ search_replace ▾ ›");
    wait_for_project_config_value(&fixture, "edit.mode", Some("search_replace"));
}
