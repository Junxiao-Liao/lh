use super::{CTRL_C, CTRL_S, DOWN, END, HOME, LEFT, RIGHT, configured, press, selected_row};
use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::wait_for_project_config_value;
use lh_e2e::pty::{
    Pty, focused_pane_column, line_containing, status_line, wait_for, wait_for_screen,
};

const EXTENSION_WITH_SETTINGS: &str = r#"name = "settled"
version = "0.2.0"
description = "Two settings"
entry = "main.lua"
kinds = ["tool"]

[[config]]
name = "limit"
type = "integer"
default = "5"
min = 1
max = 100

[[config]]
name = "place"
type = "string"
default = ""
"#;

fn open_settings_page(pty: &mut Pty, page: usize) {
    press(pty, "/config\r");
    wait_for(pty, "API format");
    press(pty, &DOWN.repeat(page));
    press(pty, RIGHT);
    wait_for_screen(
        pty,
        |s| focused_pane_column(s).is_some_and(|column| column > 20),
        "the page",
    );
}

#[test]
fn ctrl_c_in_the_settings_of_an_extension_saves_the_valid_edits() {
    let fixture = configured("screens-ctrl-c");
    let source = fixture.write_extension("settled-ext", EXTENSION_WITH_SETTINGS, "return {}\n");
    fixture.install_extension(&source, None);
    let mut pty = fixture.spawn_tui(120, 34);
    wait_for(&mut pty, "Quick Start");
    open_settings_page(&mut pty, 3);
    press(&mut pty, &format!("{DOWN}\r"));
    wait_for(&mut pty, "▶ Enabled");
    press(&mut pty, &format!("{DOWN}\r"));
    wait_for(&mut pty, "1 to 100");
    press(&mut pty, "42\r");
    wait_for_screen(
        &mut pty,
        |s| line_containing(s, "limit").is_some_and(|row| row.contains("42") && !row.contains("5")),
        "typing replaced the old number",
    );
    press(&mut pty, &format!("{DOWN}\rhere\r"));
    wait_for_screen(
        &mut pty,
        |s| s.contains("here") && !s.contains("enter save"),
        "the second value",
    );
    press(&mut pty, CTRL_C);
    let closed = wait_for_screen(
        &mut pty,
        |s| !s.contains("lh › config") && s.contains("applied settled"),
        "the settings are saved and closed",
    );
    assert!(closed.contains("Quick Start"), "{closed}");
    wait_for_project_config_value(&fixture, "ext.settled.limit", Some("42"));
    wait_for_project_config_value(&fixture, "ext.settled.place", Some("here"));
}

#[test]
fn a_value_for_all_projects_says_when_this_project_keeps_its_own() {
    let fixture = configured("screens-scopes");
    fixture.configure_key("edit.mode", "patch");
    let mut pty = fixture.spawn_tui(120, 34);
    wait_for(&mut pty, "Quick Start");
    open_settings_page(&mut pty, 2);
    let project = wait_for(&mut pty, "unified diff");
    assert!(selected_row(&project).contains("project"), "{project}");
    press(&mut pty, CTRL_S);
    press(&mut pty, "\r");
    let choices = wait_for(&mut pty, "enter select");
    assert!(choices.contains("● patch"), "{choices}");
    press(&mut pty, HOME);
    wait_for(&mut pty, "▶ ○ exact");
    press(&mut pty, END);
    wait_for(&mut pty, "▶ ○ lazy");
    press(&mut pty, "\r");
    wait_for(&mut pty, "this project keeps its own value");
    assert_eq!(
        fixture
            .scoped_config_value("edit.mode", WriteScope::Global)
            .as_deref(),
        Some("lazy")
    );
    assert_eq!(
        fixture.project_config_value("edit.mode").as_deref(),
        Some("patch")
    );
}

#[test]
fn left_returns_to_the_list_of_pages_in_a_narrow_window() {
    let fixture = configured("screens-left");
    let mut pty = fixture.spawn_tui(60, 20);
    wait_for(&mut pty, "Quick Start");
    press(&mut pty, "/config\r");
    wait_for(&mut pty, "enter open · esc close");
    press(&mut pty, RIGHT);
    wait_for(&mut pty, "enter change · esc back");
    press(&mut pty, LEFT);
    let pages = wait_for(&mut pty, "enter open · esc close");
    assert!(pages.contains("Approvals"), "{pages}");
    assert!(!pages.contains("API format"), "{pages}");
}

#[test]
fn a_model_without_effort_levels_is_shown_without_an_effort() {
    let fixture = configured("screens-no-effort");
    fixture.configure_key("model", "mock/m2");
    fixture.configure_key("thinking", "0");
    let mut pty = fixture.spawn_tui(120, 34);
    wait_for(&mut pty, "Quick Start");
    press(&mut pty, "/config\r");
    let models = wait_for_screen(
        &mut pty,
        |s| s.contains("API format") && s.contains("mock/m2"),
        "the models",
    );
    assert!(!models.contains("m2 ·"), "{models}");
}

fn choose_model(pty: &mut Pty, model: &str) {
    press(pty, &format!("/model {model}\r"));
    wait_for_screen(
        pty,
        |s| selected_row(s).contains(model) && s.contains("ctrl+s"),
        "the model in the list",
    );
    press(pty, "\r");
}

fn wait_for_status(pty: &mut Pty, text: &str) -> String {
    wait_for_screen(pty, |s| status_line(s).contains(text), text)
}

#[test]
fn the_chosen_effort_is_still_there_after_a_model_without_effort_levels() {
    let fixture = configured("screens-kept-effort");
    fixture.configure_key("thinking", "1");
    let mut pty = fixture.spawn_tui(120, 34);
    wait_for(&mut pty, "Quick Start");
    wait_for_status(&mut pty, "m1 high");
    choose_model(&mut pty, "m2");
    let without_levels = wait_for_status(&mut pty, "m2");
    assert!(
        !status_line(&without_levels).contains("high"),
        "{without_levels}"
    );
    wait_for_project_config_value(&fixture, "model", Some("mock/m2"));
    assert_eq!(
        fixture.project_config_value("thinking").as_deref(),
        Some("1")
    );
    choose_model(&mut pty, "m1");
    wait_for(&mut pty, "esc back to models");
    press(&mut pty, "\r");
    wait_for_status(&mut pty, "m1 high");
}
