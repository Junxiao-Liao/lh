use crate::{CTRL_S, DOWN, configured, press, selected_row};
use lh_e2e::pty::{Pty, line_containing, text_position, wait_for, wait_for_screen};

fn open_new_lua_extension(pty: &mut Pty) {
    press(pty, "/config\r");
    wait_for(pty, "installed");
    press(pty, &format!("{}\r", DOWN.repeat(4)));
    wait_for(pty, "+ Add your own extension");
    press(pty, "\r");
    wait_for(pty, "New Lua extension");
    press(pty, &format!("{DOWN}\r"));
    wait_for(pty, "[ Create ]");
}

#[test]
fn the_end_of_a_long_text_in_wide_letters_stays_inside_its_field() {
    let fixture = configured("screens-wide-letters");
    let mut pty = fixture.spawn_tui(60, 20);
    wait_for(&mut pty, "Quick Start");
    open_new_lua_extension(&mut pty);
    press(
        &mut pty,
        "日本語の長い名前をこの欄に書くとどこまで見えるか試す終わり",
    );
    let typed = wait_for_screen(
        &mut pty,
        |s| line_containing(s, "Name *").is_some_and(|row| row.contains("試す終わり")),
        "the end of the text",
    );
    assert!(!typed.contains("日本語"), "{typed}");
    press(&mut pty, "\x1b[H");
    wait_for_screen(
        &mut pty,
        |s| line_containing(s, "Name *").is_some_and(|row| row.contains("日本語の長い")),
        "the start of the text",
    );
}

#[test]
fn the_hint_of_a_field_stays_in_place_when_the_field_is_chosen() {
    let fixture = configured("screens-field-hint");
    let mut pty = fixture.spawn_tui(60, 20);
    wait_for(&mut pty, "Quick Start");
    open_new_lua_extension(&mut pty);
    let before = text_position(&pty.screen_text(), "default: 0.1.0");
    assert!(before.is_some());
    press(&mut pty, &DOWN.repeat(2));
    let chosen = wait_for_screen(
        &mut pty,
        |s| selected_row(s).contains("Version"),
        "the version",
    );
    assert_eq!(text_position(&chosen, "default: 0.1.0"), before, "{chosen}");
}

#[test]
fn only_the_chosen_value_of_a_form_is_in_brackets() {
    let fixture = configured("screens-form-choice");
    let mut pty = fixture.spawn_tui(60, 20);
    wait_for(&mut pty, "Quick Start");
    open_new_lua_extension(&mut pty);
    let form = pty.screen_text();
    let kind = line_containing(&form, "Kind").unwrap();
    assert!(kind.contains("[tool]"), "{form}");
    assert!(!kind.contains("[command]"), "{form}");
    press(&mut pty, DOWN);
    let chosen = wait_for_screen(&mut pty, |s| selected_row(s).contains("Kind"), "the kind");
    assert_eq!(
        text_position(&chosen, "command"),
        text_position(&form, "command"),
        "{chosen}"
    );
}

#[test]
fn a_new_extension_is_made_for_the_project_when_the_title_row_says_so() {
    let fixture = configured("screens-project-extension");
    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Quick Start");
    open_new_lua_extension(&mut pty);
    let form = pty.screen_text();
    assert!(
        line_containing(&form, "› add an extension").is_some_and(|row| {
            row.contains("project") && row.contains("global") && row.contains("ctrl+s")
        }),
        "{form}"
    );
    assert!(!form.contains("Scope"), "{form}");
    press(&mut pty, "project_tool");
    press(&mut pty, CTRL_S);
    press(&mut pty, &format!("{}\r", DOWN.repeat(5)));
    wait_for(&mut pty, "extension project_tool ready");
    let made = "project_tool/extension.toml";
    assert!(
        fixture
            .project_paths()
            .extensions_directory()
            .join(made)
            .is_file()
    );
    assert!(!fixture.roots().global_extensions_dir().join(made).exists());
}
