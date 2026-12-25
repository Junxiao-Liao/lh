use std::time::Duration;

use lh_e2e::pty::wait_for;

use super::configured_fixture;

#[test]
fn the_selected_row_and_value_are_reversed_without_colors() {
    let fixture = configured_fixture("selection-without-colors");
    let mut pty = fixture.spawn_tui_with_args(&[], &[("NO_COLOR", "1")], 100, 32);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "Wire Protocol");
    pty.read_for(Duration::from_millis(200));
    let reversed = pty.reversed_text();
    assert_eq!(reversed.len(), 2, "{reversed:?}");
    assert!(reversed[0].contains("project"), "{reversed:?}");
    assert_eq!(reversed[1].trim(), "▶ Models");
    assert!(
        !pty.shows_colors(),
        "colors were written although NO_COLOR is set"
    );
}

#[test]
fn the_default_theme_reverses_the_selected_row_so_light_terminals_can_show_it() {
    let fixture = configured_fixture("selection-default-theme");
    let mut pty = fixture.open_workspace();
    pty.write("/").unwrap();
    wait_for(&mut pty, "/login");
    pty.read_for(Duration::from_millis(200));
    let reversed = pty.reversed_text();
    assert!(
        reversed.iter().any(|row| row.starts_with("▶ /login")),
        "{reversed:?}"
    );
}
