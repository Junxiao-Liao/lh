use lh_e2e::pty::{text_position, wait_for, wait_for_screen};

use super::{active_x, configured_fixture, open_config};

#[test]
fn config_opens_on_rail_previews_sections_and_handles_boundaries() {
    let fixture = configured_fixture("config-rail-contract");
    fixture.configure_key("theme", "16-color");
    let mut pty = fixture.spawn_tui(120, 34);
    wait_for(&mut pty, "Quick Start");
    let initial = open_config(&mut pty);
    assert!(active_x(&initial) < 24);
    pty.write("\x1b[B").unwrap();
    assert!(active_x(&wait_for(&mut pty, "Permission mode")) < 24);
    pty.write("\x1b[F").unwrap();
    let diagnostics = wait_for(&mut pty, "Debug Log");
    assert!(
        active_x(&diagnostics) < 24
            && !diagnostics.contains("Custom Keys")
            && !diagnostics.contains("Orphaned Extension Settings")
    );
    pty.write("\x1b[Z").unwrap();
    assert!(active_x(&wait_for(&mut pty, "Color theme")) < 24);
    pty.write("\x1b[C").unwrap();
    wait_for_screen(
        &mut pty,
        |s| text_position(s, "● active").is_some_and(|(x, _)| x > 24),
        "Right enters body",
    );
    pty.write("\x1b[D").unwrap();
    assert!(
        wait_for_screen(
            &mut pty,
            |s| text_position(s, "● active").is_some_and(|(x, _)| x < 24),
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
    assert_eq!(initial.matches("● active").count(), 1);
    assert!(
        initial.contains("tab sections")
            && initial.contains("←→ pane/value")
            && initial.contains("enter open")
    );
    assert!(active_x(&initial) < 24);

    pty.write("\t").unwrap();
    assert!(active_x(&wait_for(&mut pty, "Permission mode")) < 24);
    pty.write("\x1b[Z").unwrap();
    assert!(active_x(&wait_for(&mut pty, "Model & Effort Cascade")) < 24);
    pty.write("\x1b[C").unwrap();
    let body = wait_for_screen(
        &mut pty,
        |s| text_position(s, "● active").is_some_and(|(x, _)| x > 24),
        "focus body",
    );
    assert!(body.contains("enter change"));
    pty.write("\t").unwrap();
    assert!(active_x(&wait_for(&mut pty, "Permission mode")) > 24);
    pty.write("\x1b[Z").unwrap();
    wait_for(&mut pty, "Model & Effort Cascade");
    for _ in 0..4 {
        pty.write("\t").unwrap();
    }
    wait_for(&mut pty, "Add your own extension");
    pty.write("\x1b[C").unwrap();
    let extensions = wait_for_screen(
        &mut pty,
        |s| {
            s.contains("Add your own extension")
                && text_position(s, "● active").is_some_and(|(x, _)| x > 24)
        },
        "extensions body",
    );
    assert!(!extensions.contains("Reload extensions") && active_x(&extensions) > 24);
}

#[test]
fn config_split_rail_focus_preview_and_home_end_navigation() {
    let fixture = configured_fixture("config-split-rail-navigation");
    let mut pty = fixture.spawn_tui(120, 35);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    assert!(
        !wait_for(&mut pty, "Model + effort cascade")
            .contains("Permission mode, saved grants, trust")
    );
    pty.write("\x1b[B").unwrap();
    wait_for(&mut pty, "Permission mode, saved grants, trust");
    pty.write("\x1b[C").unwrap();
    wait_for(&mut pty, "manual asks before every change");
    pty.write("\x1b[D").unwrap();
    wait_for(&mut pty, "Permission mode, saved grants, trust");
    pty.write("\x1b[F").unwrap();
    wait_for(&mut pty, "Storage limits and debug log rotation");
    pty.write("\x1b[H").unwrap();
    wait_for(&mut pty, "Model + effort cascade");
    pty.write("\x1b[C").unwrap();
    wait_for(&mut pty, "This is your primary model.");
    pty.write("\x1b[F").unwrap();
    wait_for(
        &mut pty,
        "Override the wire protocol for a specific provider/model reference",
    );
    pty.write("\x1b[H").unwrap();
    wait_for(&mut pty, "This is your primary model.");
}
