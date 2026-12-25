use lh_e2e::pty::{focused_pane_column, wait_for, wait_for_screen};

use super::{configured_fixture, focused_x, open_config};

#[test]
fn config_opens_on_rail_previews_sections_and_handles_boundaries() {
    let fixture = configured_fixture("config-rail-contract");
    fixture.configure_key("theme", "16-color");
    let mut pty = fixture.spawn_tui(120, 34);
    wait_for(&mut pty, "Quick Start");
    let initial = open_config(&mut pty);
    assert!(focused_x(&initial) < 20);
    pty.write("\x1b[B").unwrap();
    assert!(focused_x(&wait_for(&mut pty, "Permission mode")) < 20);
    pty.write("\x1b[F").unwrap();
    let diagnostics = wait_for(&mut pty, "Debug log of each session");
    assert!(
        focused_x(&diagnostics) < 20
            && !diagnostics.contains("Custom Keys")
            && !diagnostics.contains("Unused settings")
    );
    pty.write("\x1b[Z").unwrap();
    assert!(focused_x(&wait_for(&mut pty, "Color theme")) < 20);
    pty.write("\x1b[C").unwrap();
    wait_for_screen(
        &mut pty,
        |s| focused_pane_column(s).is_some_and(|x| x > 20),
        "Right enters body",
    );
    pty.write("\x1b[D").unwrap();
    assert!(
        wait_for_screen(
            &mut pty,
            |s| focused_pane_column(s).is_some_and(|x| x < 20),
            "Left returns rail"
        )
        .contains("Color theme")
    );
}

#[test]
fn config_split_view_tab_cycles_sections_and_arrows_switch_panes() {
    let fixture = configured_fixture("config-split");
    let mut pty = fixture.spawn_tui(120, 34);
    wait_for(&mut pty, "Quick Start");
    let initial = open_config(&mut pty);
    assert_eq!(initial.matches('┏').count(), 1);
    assert!(
        initial.contains("tab sections")
            && initial.contains("←→ pane/value")
            && initial.contains("enter open")
    );
    assert!(focused_x(&initial) < 20);

    pty.write("\t").unwrap();
    assert!(focused_x(&wait_for(&mut pty, "Permission mode")) < 20);
    pty.write("\x1b[Z").unwrap();
    assert!(focused_x(&wait_for(&mut pty, "API format")) < 20);
    pty.write("\x1b[C").unwrap();
    let body = wait_for_screen(
        &mut pty,
        |s| focused_pane_column(s).is_some_and(|x| x > 20),
        "focus body",
    );
    assert!(body.contains("enter change"));
    pty.write("\t").unwrap();
    assert!(focused_x(&wait_for(&mut pty, "Permission mode")) > 20);
    pty.write("\x1b[Z").unwrap();
    wait_for(&mut pty, "API format");
    for _ in 0..4 {
        pty.write("\t").unwrap();
    }
    wait_for(&mut pty, "Add your own extension");
    pty.write("\x1b[C").unwrap();
    let extensions = wait_for_screen(
        &mut pty,
        |s| s.contains("Add your own extension") && focused_pane_column(s).is_some_and(|x| x > 20),
        "extensions body",
    );
    assert!(!extensions.contains("Reload extensions") && focused_x(&extensions) > 20);
}

#[test]
fn config_split_rail_focus_preview_and_home_end_navigation() {
    let fixture = configured_fixture("config-split-rail-navigation");
    let mut pty = fixture.spawn_tui(120, 35);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    assert!(!wait_for(&mut pty, "API format").contains("Permission mode"));
    pty.write("\x1b[B").unwrap();
    let preview = wait_for(&mut pty, "Permission mode");
    assert!(!preview.contains("asks before every change"), "{preview}");
    pty.write("\x1b[C").unwrap();
    wait_for(&mut pty, "asks before every change and command");
    pty.write("\x1b[D").unwrap();
    wait_for_screen(
        &mut pty,
        |s| !s.contains("asks before every change"),
        "the note belongs to the focused row",
    );
    pty.write("\x1b[F").unwrap();
    wait_for(&mut pty, "Kept per project");
    pty.write("\x1b[H").unwrap();
    wait_for(&mut pty, "API format");
    pty.write("\x1b[C").unwrap();
    wait_for(&mut pty, "▶ Primary");
    pty.write("\x1b[F").unwrap();
    wait_for(&mut pty, "▶ + Set for one model");
    pty.write("\x1b[H").unwrap();
    wait_for(&mut pty, "▶ Primary");
}
