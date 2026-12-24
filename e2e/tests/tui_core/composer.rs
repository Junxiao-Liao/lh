use std::time::Duration;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::pty::{status_line, wait_for, wait_for_screen, wait_for_visible};

use super::{configured_fixture, dismiss_setup};

fn composer_case(
    fixture: &TestFixture,
    initial: &str,
    keys: &str,
    inserted: &str,
    expected: &str,
    rejected: &str,
) {
    let mut pty = fixture.open_workspace();
    pty.write(initial).unwrap();
    wait_for(&mut pty, initial);
    pty.write(keys).unwrap();
    pty.write(inserted).unwrap();
    let screen = wait_for(&mut pty, expected);
    assert!(
        !screen.contains(rejected),
        "composer leaked unedited key path {rejected:?}: {screen:?}"
    );
}

#[test]
fn composer_supports_standard_word_deletion_and_movement_keys() {
    let fixture = configured_fixture("composer-keys");
    composer_case(
        &fixture,
        "alpha beta gamma",
        "\x1b[127;5u",
        "X",
        "alpha beta X",
        "gammaX",
    );
    composer_case(
        &fixture,
        "alpha beta gamma",
        "\x1b[127;3u",
        "X",
        "alpha beta X",
        "gammaX",
    );
    composer_case(
        &fixture,
        "alpha beta gamma",
        "\x1b[1;5D\x1b[3;5~",
        "X",
        "alpha beta X",
        "Xgamma",
    );
    composer_case(
        &fixture,
        "alpha beta gamma",
        "\x1b[1;5D\x1b[3;3~",
        "X",
        "alpha beta X",
        "Xgamma",
    );
    composer_case(
        &fixture,
        "alpha beta gamma",
        "\x1b[1;5D",
        "X",
        "alpha beta Xgamma",
        "gammaX",
    );
    composer_case(
        &fixture,
        "alpha beta gamma",
        "\x1b[1;3D",
        "X",
        "alpha beta Xgamma",
        "gammaX",
    );
    composer_case(
        &fixture,
        "alpha beta",
        "\x1b[H\x1b[1;5C",
        "X",
        "alpha Xbeta",
        "betaX",
    );
    composer_case(
        &fixture,
        "alpha beta",
        "\x1b[H\x1b[1;3C",
        "X",
        "alpha Xbeta",
        "betaX",
    );
    composer_case(
        &fixture,
        "beta",
        "\x1b[1;5H",
        "alpha ",
        "alpha beta",
        "betaalpha",
    );
    composer_case(
        &fixture,
        "alpha beta",
        "\x1b[H\x1b[1;5F",
        "X",
        "alpha betaX",
        "Xalpha",
    );
    composer_case(
        &fixture,
        "alpha beta",
        "\x1b[H",
        "X",
        "Xalpha beta",
        "alpha betaX",
    );
    composer_case(
        &fixture,
        "alpha beta",
        "\x1b[H\x1b[F",
        "X",
        "alpha betaX",
        "Xalpha beta",
    );
}

#[test]
fn composer_undo_redo_work_and_ctrl_u_is_unbound() {
    let fixture = configured_fixture("composer-undo");
    let mut pty = fixture.open_workspace();
    pty.write("ZQXY").unwrap();
    wait_for(&mut pty, "ZQXY");
    pty.write("\x1a").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("ZQXY"),
        "undo removes char",
    );
    pty.write("\x1b[122;6u").unwrap();
    wait_for(&mut pty, "ZQXY");
    pty.write("\x1a").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("ZQXY"),
        "undo before redo",
    );
    pty.write("\x19").unwrap();
    wait_for(&mut pty, "ZQXY");
    pty.write("\x7f\x7f\x7f\x7falpha").unwrap();
    wait_for(&mut pty, "alpha");
    pty.write("\x15X").unwrap();
    assert!(wait_for(&mut pty, "alphaX").contains("alphaX"));
}

fn clear_form_field(pty: &mut lh_e2e::pty::Pty) {
    pty.write("\x1b[F").unwrap();
    pty.write(&"\x7f".repeat(80)).unwrap();
    pty.write(&"\x1b[3~".repeat(80)).unwrap();
}

fn form_editing_case(
    pty: &mut lh_e2e::pty::Pty,
    initial: &str,
    keys: &str,
    inserted: &str,
    expected: &str,
) {
    clear_form_field(pty);
    pty.write(initial).unwrap();
    wait_for(pty, initial);
    pty.write(keys).unwrap();
    pty.write(inserted).unwrap();
    wait_for(pty, expected);
}

#[test]
fn form_fields_use_standard_editing_keys_and_ctrl_u_is_unbound() {
    let fixture = TestFixture::new("form-keys");
    fixture.suppress_official_extensions();
    fixture.install_mock_provider("http://127.0.0.1:9");
    let mut pty = fixture.spawn_tui(100, 32);
    wait_for(&mut pty, "Setup Checklist");
    for _ in 0..5 {
        pty.write("\x1b[B").unwrap();
    }
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Add your own extension");
    pty.write("\x1b[B\r").unwrap();
    wait_for(&mut pty, "Create Starter Lua Extension");

    pty.write("alpha").unwrap();
    wait_for(&mut pty, "alpha");
    pty.write("\x15X").unwrap();
    wait_for(&mut pty, "alphaX");
    form_editing_case(
        &mut pty,
        "alpha beta gamma",
        "\x1b[1;5D",
        "X",
        "alpha beta Xgamma",
    );
    form_editing_case(
        &mut pty,
        "alpha beta gamma",
        "\x1b[1;3D",
        "X",
        "alpha beta Xgamma",
    );
    form_editing_case(
        &mut pty,
        "alpha beta gamma",
        "\x1b[127;5u",
        "X",
        "alpha beta X",
    );
    form_editing_case(
        &mut pty,
        "alpha beta gamma",
        "\x1b[127;3u",
        "X",
        "alpha beta X",
    );
    form_editing_case(
        &mut pty,
        "alpha beta gamma",
        "\x1b[1;5D\x1b[3;5~",
        "X",
        "alpha beta X",
    );
    form_editing_case(
        &mut pty,
        "alpha beta gamma",
        "\x1b[1;5D\x1b[3;3~",
        "X",
        "alpha beta X",
    );
    form_editing_case(
        &mut pty,
        "alpha beta",
        "\x1b[H\x1b[1;5C",
        "X",
        "alpha Xbeta",
    );
    form_editing_case(
        &mut pty,
        "alpha beta",
        "\x1b[H\x1b[1;3C",
        "X",
        "alpha Xbeta",
    );
    form_editing_case(&mut pty, "alpha beta", "\x1b[H", "X", "Xalpha beta");
    form_editing_case(&mut pty, "alpha beta", "\x1b[H\x1b[F", "X", "alpha betaX");
}

#[test]
fn typing_brief_mode_and_setup_removal_contracts_hold() {
    let fixture = configured_fixture("setup-removed");
    let mut pty = fixture.open_workspace();
    assert!(!pty.screen_text().contains("/setup"));
    pty.write("/").unwrap();
    let completion = wait_for_screen(
        &mut pty,
        |s| s.contains("/config") && s.contains("enter run"),
        "slash completion",
    );
    assert!(!completion.contains("/setup"));
    pty.write("mod").unwrap();
    let model_completion = wait_for_screen(
        &mut pty,
        |s| s.contains("/model") && s.contains("search and select the session model"),
        "model completion",
    );
    assert!(model_completion.contains("enter run"));
    pty.write("\x1b\x7f\x7f\x7f\x7f/help\r").unwrap();
    let help = wait_for_screen(
        &mut pty,
        |screen| screen.contains("keys & commands") && screen.contains("/login"),
        "help overlay opens",
    );
    assert!(!help.contains("/setup"));
    pty.write("\x1b").unwrap();
    let closed = wait_for_screen(
        &mut pty,
        |screen| !screen.contains("keys & commands"),
        "Esc closes help overlay",
    );
    assert!(status_line(&closed).contains("brief"));
    pty.write("\x0f").unwrap();
    assert!(!status_line(&wait_for(&mut pty, "full mode")).contains("brief"));
    pty.write("\x0f").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| status_line(screen).contains("brief"),
        "restore brief mode",
    );

    pty.write("/model\r").unwrap();
    wait_for(&mut pty, "type to filter");
    pty.write("sonnet").unwrap();
    wait_for(&mut pty, "sonnet");
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("step 1 of 2"),
        "Esc closes model picker",
    );
    pty.write("ok").unwrap();
    wait_for_visible(&mut pty, "ok");

    let empty = TestFixture::new("resume-esc");
    let mut resume_pty = empty.spawn_tui_with_args(&["resume", "--last"], &[], 80, 24);
    wait_for(&mut resume_pty, "no previous sessions to resume");
    resume_pty.write("abc\x1b").unwrap();
    resume_pty.read_for(Duration::from_millis(120));
    resume_pty.write("\x1b").unwrap();
    resume_pty.read_for(Duration::from_millis(80));
    resume_pty.write("\x1b").unwrap();
    resume_pty.read_for(Duration::from_millis(200));
    resume_pty.write("q").unwrap();
    wait_for_visible(&mut resume_pty, "q");

    let unconfigured = TestFixture::new("setup-auto-open");
    unconfigured.suppress_official_extensions();
    unconfigured.install_mock_provider("http://127.0.0.1:9");
    let mut auto = unconfigured.spawn_tui(100, 32);
    assert!(wait_for(&mut auto, "Setup Checklist").contains("1. Provider"));
    dismiss_setup(&mut auto);
}
