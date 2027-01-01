use std::time::Duration;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::pty::{Pty, mouse_click, status_line, wait_for, wait_for_screen, wait_for_visible};

use super::{configured_fixture, dismiss_setup, spawn_reply_session};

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

fn typed_mark_lands_at(pty: &mut lh_e2e::pty::Pty, keys: &str, expected: &str) {
    pty.write(keys).unwrap();
    pty.write("X").unwrap();
    wait_for(pty, expected);
    pty.write("\x1a").unwrap();
    wait_for_screen(pty, |screen| !screen.contains(expected), "undo the mark");
}

fn replace_draft(pty: &mut lh_e2e::pty::Pty, draft: &str, last_drawn: &str) {
    pty.write(TEXT_END).unwrap();
    pty.write(&"\x7f".repeat(130)).unwrap();
    pty.write(draft).unwrap();
    wait_for(pty, last_drawn);
}

const TEXT_START: &str = "\x1b[1;5H";
const TEXT_END: &str = "\x1b[1;5F";
const UP: &str = "\x1b[A";
const DOWN: &str = "\x1b[B";
const LEFT: &str = "\x1b[D";
const RIGHT: &str = "\x1b[C";

#[test]
fn up_and_down_follow_the_drawn_rows() {
    let (_fixture, _server, mut pty) = spawn_reply_session("drawn-rows", "FIRST_ANSWER", 40, 32);
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("FIRST_ANSWER") && !status_line(screen).contains("running"),
        "first answer",
    );
    let split = |letter: &str, before: usize, after: usize| {
        format!("{}X{}", letter.repeat(before), letter.repeat(after))
    };
    let three_rows = format!("{}{}{}", "k".repeat(37), "l".repeat(37), "m".repeat(10));
    let last_row = format!("  {}", "m".repeat(10));

    replace_draft(&mut pty, &three_rows, &last_row);
    typed_mark_lands_at(&mut pty, UP, &split("l", 10, 26));
    typed_mark_lands_at(&mut pty, UP, &split("k", 10, 26));
    typed_mark_lands_at(&mut pty, DOWN, &split("l", 10, 26));
    let second_row_start = format!("{TEXT_START}{}", RIGHT.repeat(37));
    typed_mark_lands_at(&mut pty, &second_row_start, &split("l", 0, 36));
    typed_mark_lands_at(&mut pty, UP, &split("k", 0, 36));
    typed_mark_lands_at(&mut pty, &DOWN.repeat(2), &split("m", 0, 10));

    pty.write(TEXT_END).unwrap();
    pty.write(&UP.repeat(2)).unwrap();
    pty.read_for(Duration::from_millis(200));
    let screen = pty.screen_text();
    assert!(
        screen.contains(&last_row),
        "a message replaced the draft before its first row: {screen}"
    );
    pty.write(UP).unwrap();
    wait_for(&mut pty, "▶ show the copy fixture");
    pty.write(DOWN).unwrap();
    wait_for(&mut pty, &last_row);

    let full_rows = ["k", "l", "m"].map(|letter| letter.repeat(37)).concat();
    replace_draft(&mut pty, &full_rows, &"m".repeat(37));
    typed_mark_lands_at(&mut pty, &UP.repeat(2), &split("k", 36, 0));

    let short_middle = format!("{}sss\x1b\r{}", "p".repeat(37), "r".repeat(20));
    replace_draft(&mut pty, &short_middle, &"r".repeat(20));
    typed_mark_lands_at(
        &mut pty,
        &format!("{}{}", LEFT.repeat(5), UP.repeat(2)),
        &split("p", 15, 21),
    );
    typed_mark_lands_at(&mut pty, &DOWN.repeat(2), &split("r", 15, 5));

    let wide = format!("{}{}vwxyz", "漢".repeat(18), "字".repeat(18));
    replace_draft(&mut pty, &wide, "  wxyz");
    typed_mark_lands_at(&mut pty, UP, "  字字X字");

    let pasted = ["pasted"; 12].join("\n");
    let around_paste = format!(
        "zz\x1b[200~{pasted}\x1b[201~{}{}",
        "y".repeat(18),
        "w".repeat(15)
    );
    replace_draft(&mut pty, &around_paste, &"w".repeat(15));
    typed_mark_lands_at(&mut pty, UP, "zz[Pasted 12 lines]Xyyy");

    replace_draft(&mut pty, &three_rows, &last_row);
    pty.resize(60, 32).unwrap();
    wait_for(&mut pty, &format!("{}{}", "k".repeat(37), "l".repeat(20)));
    typed_mark_lands_at(&mut pty, UP, &split("k", 27, 10));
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
    wait_for(&mut pty, "Start chatting");
    pty.write("\x1b[F\x1b[A\r").unwrap();
    wait_for(&mut pty, "› add an extension");
    pty.write("\x1b[B\r").unwrap();
    wait_for(&mut pty, "[ Create ]");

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
        |s| s.contains("/model") && s.contains("choose the model"),
        "model completion",
    );
    assert!(model_completion.contains("enter run"));
    pty.write("\x1b").unwrap();
    pty.write("\x7f\x7f\x7f\x7f/help\r").unwrap();
    let help = wait_for_screen(
        &mut pty,
        |screen| screen.contains("lh › help") && screen.contains("/login"),
        "help overlay opens",
    );
    assert!(!help.contains("/setup"));
    pty.write("\x1b").unwrap();
    let closed = wait_for_screen(
        &mut pty,
        |screen| !screen.contains("lh › help"),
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
    wait_for(&mut pty, "model · Primary");
    pty.write("sonnet").unwrap();
    wait_for(&mut pty, "sonnet");
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("model · Primary"),
        "Esc closes model picker",
    );
    pty.write("ok").unwrap();
    wait_for_visible(&mut pty, "ok");

    let empty = TestFixture::new("resume-esc");
    let mut resume_pty = empty.spawn_tui_with_args(&["resume", "--last"], &[], 80, 24);
    wait_for(&mut resume_pty, "no earlier sessions");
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
    assert!(wait_for(&mut auto, "Start chatting").contains("needs a model"));
    dismiss_setup(&mut auto);
}

#[test]
fn a_long_message_wraps_between_words() {
    let (_fixture, _server, mut pty) = spawn_reply_session("word-wrap", "FIRST_ANSWER", 40, 32);
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("FIRST_ANSWER") && !status_line(screen).contains("running"),
        "first answer",
    );
    let first_row = "k".repeat(30);
    let word = "abcdefghijklmn";
    let last_row = format!("  {word} end");
    replace_draft(&mut pty, &format!("{first_row} {word} end"), &last_row);
    typed_mark_lands_at(
        &mut pty,
        UP,
        &format!("{}X{}", "k".repeat(18), "k".repeat(12)),
    );
    typed_mark_lands_at(&mut pty, DOWN, &format!("{last_row}X"));
    let first_letter = format!("{TEXT_START}{}", RIGHT.repeat(31));
    typed_mark_lands_at(&mut pty, &first_letter, &format!("  X{word}"));
    typed_mark_lands_at(&mut pty, LEFT, &format!("{first_row}X"));

    let row = pty
        .screen_text()
        .lines()
        .position(|line| line.contains(&last_row))
        .unwrap_or_else(|| panic!("no row {last_row:?} in {}", pty.screen_text()));
    mouse_click(&mut pty, 6, row + 1);
    typed_mark_lands_at(&mut pty, "", "  abcXdefghijklmn end");
}

fn wait_for_cursor_column(pty: &mut Pty, column: u16, description: &str) {
    pty.wait_for_condition(
        |pty| pty.cursor_position().1 == column,
        description,
        Duration::from_secs(6),
    )
    .unwrap();
}

#[test]
fn eol_character_and_overlong_token_stay_visible_without_clipping() {
    let fixture = configured_fixture("composer-eol-clip");
    let mut pty = fixture.spawn_tui(40, 24);
    wait_for(&mut pty, "Quick Start");

    let exact_row = "a".repeat(37);
    pty.write(&exact_row).unwrap();
    let full = wait_for(&mut pty, &format!("▶ {exact_row}"));
    wait_for_cursor_column(
        &mut pty,
        39,
        &format!("EOL cursor must sit after the 37th char without overlapping it: {full:?}"),
    );

    pty.write("b").unwrap();
    let wrapped = wait_for_screen(
        &mut pty,
        |s| s.contains(&format!("▶ {exact_row}")) && s.contains("  b"),
        "overlong non-space token wraps cleanly after EOL",
    );
    wait_for_cursor_column(&mut pty, 3, "the cursor follows the wrapped character");

    mouse_click(
        &mut pty,
        39,
        wrapped
            .lines()
            .position(|line| line.contains(&format!("▶ {exact_row}")))
            .unwrap()
            + 1,
    );
    pty.write("Z").unwrap();
    let clicked = wait_for_screen(
        &mut pty,
        |s| s.contains(&format!("▶ {}Z", "a".repeat(36))) && s.contains("  ab"),
        "clicking last char on wrapped row lands before it",
    );
    assert!(clicked.contains("  ab"), "{clicked:?}");
    pty.write("\x1a").unwrap();
    wait_for_screen(
        &mut pty,
        |s| !s.contains(&format!("{}Z", "a".repeat(36))),
        "undo click mark",
    );

    pty.write(&format!("{TEXT_END}{}", "\x7f".repeat(45)))
        .unwrap();
    let space_row = "c".repeat(37);
    let space_edge = format!("{space_row} ");
    pty.write(&space_edge).unwrap();
    wait_for_screen(
        &mut pty,
        |s| {
            let lines: Vec<&str> = s.lines().collect();
            let Some(prompt_row) = lines
                .iter()
                .position(|line| line.contains(&format!("▶ {space_row}")))
            else {
                return false;
            };
            lines
                .get(prompt_row + 2)
                .is_some_and(|line| line.starts_with('─'))
        },
        "space at exact EOL wraps cleanly onto a second row",
    );
    wait_for_cursor_column(
        &mut pty,
        3,
        "the cursor follows the space onto the second row",
    );
}

#[test]
fn keys_typed_while_the_terminal_is_resized_are_read_at_once() {
    let fixture = configured_fixture("keys-while-resizing");
    let mut pty = fixture.open_workspace();
    let mut typed = String::new();
    for (round, letter) in ('a'..='z').chain('a'..='z').enumerate() {
        typed.push(letter);
        pty.resize(if round % 2 == 0 { 99 } else { 100 }, 30)
            .unwrap();
        pty.write(&letter.to_string()).unwrap();
        wait_for(&mut pty, &format!("▶ {typed}"));
    }
}
