#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::MockChatServer;
use lh_e2e::pty::Pty;
use unicode_width::UnicodeWidthStr;

fn binary() -> &'static str {
    lh_e2e::lh_bin()
}

fn configured_fixture(tag: &str) -> TestFixture {
    let fixture = TestFixture::new(tag);
    fixture.suppress_official_extensions();
    fixture.install_mock_provider("http://127.0.0.1:9");
    fixture.configure_model_blocking("mock/m1");
    fixture
}

fn insert_project_configuration(fixture: &TestFixture, key: &str, value: &str) {
    let database_path = fixture.root.join(".agents/config.db");
    let statement = format!(
        "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('{}', '{}', 1)",
        key.replace('\'', "''"),
        value.replace('\'', "''")
    );
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async move {
        let database = turso::Builder::new_local(database_path.to_str().unwrap())
            .build()
            .await
            .unwrap()
            .connect()
            .unwrap();
        database.execute(&statement, ()).await.unwrap();
    });
}

fn spawn_tui(fixture: &TestFixture, cols: u16, rows: u16) -> Pty {
    Pty::spawn_sized(
        binary(),
        &[],
        &[
            ("HOME", fixture.home.to_str().unwrap()),
            ("TERM", "xterm-256color"),
        ],
        &fixture.root,
        cols,
        rows,
    )
    .unwrap()
}

fn wait_for(pty: &mut Pty, needle: &str) -> String {
    pty.wait_for_screen(
        |screen| screen.contains(needle),
        needle,
        Duration::from_secs(5),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    pty.screen_text()
}

fn wait_for_screen(pty: &mut Pty, predicate: impl Fn(&str) -> bool, description: &str) -> String {
    pty.wait_for_screen(predicate, description, Duration::from_secs(5))
        .unwrap_or_else(|error| panic!("{error}"));
    pty.screen_text()
}

fn open_workspace(fixture: &TestFixture) -> Pty {
    let mut pty = spawn_tui(fixture, 100, 32);
    wait_for(&mut pty, "Quick Start");
    pty
}

fn text_position(screen: &str, needle: &str) -> Option<(usize, usize)> {
    screen.lines().enumerate().find_map(|(row, line)| {
        line.find(needle)
            .map(|byte| (UnicodeWidthStr::width(&line[..byte]) + 1, row + 1))
    })
}

fn mouse_drag(pty: &mut Pty, from_x: usize, from_y: usize, to_x: usize, to_y: usize) {
    pty.write(&format!("\x1b[<0;{from_x};{from_y}M")).unwrap();
    pty.write(&format!("\x1b[<32;{to_x};{to_y}M")).unwrap();
    pty.write(&format!("\x1b[<0;{to_x};{to_y}m")).unwrap();
}

fn take_copied_text(pty: &mut Pty) -> String {
    let payloads = pty.wait_for_osc52_payloads(Duration::from_secs(3));
    assert!(!payloads.is_empty(), "mouse copy emits an OSC52 payload");
    let encoded = payloads.last().unwrap();
    let bytes = base64::engine::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded)
        .unwrap();
    String::from_utf8(bytes).unwrap()
}

fn copy_visible_target(pty: &mut Pty, target: &str) -> String {
    let screen = pty.screen_text();
    let (start_x, row) = text_position(&screen, target)
        .unwrap_or_else(|| panic!("target {target:?} visible: {screen:?}"));
    let end_x = start_x + UnicodeWidthStr::width(target);
    let _ = pty.take_osc52_payloads();
    mouse_drag(pty, start_x, row, end_x, row);
    take_copied_text(pty)
}

fn spawn_reply_session(
    tag: &str,
    reply: &str,
    cols: u16,
    rows: u16,
) -> (TestFixture, MockChatServer, Pty) {
    let fixture = TestFixture::new(tag);
    fixture.suppress_official_extensions();
    let server = MockChatServer::start(vec![reply]);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let pty = Pty::spawn_sized(
        binary(),
        &["show the copy fixture"],
        &[
            ("HOME", fixture.home.to_str().unwrap()),
            ("TERM", "xterm-256color"),
        ],
        &fixture.root,
        cols,
        rows,
    )
    .unwrap();
    (fixture, server, pty)
}

fn composer_case(
    fixture: &TestFixture,
    initial: &str,
    keys: &str,
    inserted: &str,
    expected: &str,
    rejected: &str,
) {
    let mut pty = open_workspace(fixture);
    pty.write(initial).unwrap();
    wait_for(&mut pty, initial);
    pty.write(keys).unwrap();
    pty.write(inserted).unwrap();
    let screen = wait_for(&mut pty, expected);
    assert!(
        !screen.contains(rejected),
        "composer contains the unedited key path {rejected:?}: {screen:?}"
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
    let mut pty = open_workspace(&fixture);
    pty.write("ZQXY").unwrap();
    wait_for(&mut pty, "ZQXY");
    pty.write("\x1a").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("ZQXY"),
        "Ctrl+Z undo removes the final inserted character",
    );
    pty.write("\x1b[122;6u").unwrap();
    wait_for(&mut pty, "ZQXY");
    pty.write("\x1a").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("ZQXY"),
        "Ctrl+Z undo works before Ctrl+Y redo",
    );
    pty.write("\x19").unwrap();
    wait_for(&mut pty, "ZQXY");

    pty.write("\x7f\x7f\x7f\x7f").unwrap();
    pty.write("alpha").unwrap();
    wait_for(&mut pty, "alpha");
    pty.write("\x15").unwrap();
    pty.write("X").unwrap();
    let screen = wait_for(&mut pty, "alphaX");
    assert!(
        screen.contains("alphaX"),
        "Ctrl+U must be unbound rather than clearing the composer: {screen:?}"
    );
}

fn clear_form_field(pty: &mut Pty) {
    pty.write("\x1b[F").unwrap();
    pty.write(&"\x7f".repeat(80)).unwrap();
    pty.write(&"\x1b[3~".repeat(80)).unwrap();
}

fn form_editing_case(pty: &mut Pty, initial: &str, keys: &str, inserted: &str, expected: &str) {
    clear_form_field(pty);
    pty.write(initial).unwrap();
    wait_for(pty, initial);
    pty.write(keys).unwrap();
    pty.write(inserted).unwrap();
    wait_for(pty, expected);
}

fn open_starter_extension_form(fixture: &TestFixture) -> Pty {
    let mut pty = spawn_tui(fixture, 100, 32);
    wait_for(&mut pty, "Setup Checklist");
    for _ in 0..5 {
        pty.write("\x1b[B").unwrap();
    }
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Add your own extension");
    pty.write("\x1b[B").unwrap();
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Create Starter Lua Extension");
    pty
}

#[test]
fn form_fields_use_standard_editing_keys_and_ctrl_u_is_unbound() {
    let fixture = TestFixture::new("form-keys");
    fixture.suppress_official_extensions();
    fixture.install_mock_provider("http://127.0.0.1:9");
    let mut pty = open_starter_extension_form(&fixture);

    pty.write("alpha").unwrap();
    wait_for(&mut pty, "alpha");
    pty.write("\x15").unwrap();
    pty.write("X").unwrap();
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
fn setup_is_not_a_slash_command_and_unconfigured_launch_auto_opens_onboarding() {
    let fixture = configured_fixture("setup-removed");
    let mut pty = open_workspace(&fixture);
    let welcome = pty.screen_text();
    assert!(
        !welcome.contains("/setup"),
        "welcome and quick-start text must not reference /setup: {welcome:?}"
    );
    pty.write("/").unwrap();
    let completion = wait_for(&mut pty, "/config");
    assert!(
        !completion.contains("/setup"),
        "slash completion must not contain /setup: {completion:?}"
    );
    pty.write("\x1b").unwrap();
    pty.write("\x7f").unwrap();
    pty.write("/help\r").unwrap();
    let help = wait_for(&mut pty, "/login");
    assert!(
        !help.contains("/setup"),
        "help must not contain /setup: {help:?}"
    );

    let unconfigured = TestFixture::new("setup-auto-open");
    unconfigured.suppress_official_extensions();
    unconfigured.install_mock_provider("http://127.0.0.1:9");
    let mut automatic = spawn_tui(&unconfigured, 100, 32);
    let screen = wait_for(&mut automatic, "Setup Checklist");
    assert!(
        screen.contains("1. Provider"),
        "unconfigured launch automatically opens onboarding: {screen:?}"
    );
}

fn open_config(pty: &mut Pty) -> String {
    pty.write("/config\r").unwrap();
    wait_for(pty, "Model & Effort Cascade")
}

fn active_x(screen: &str) -> usize {
    text_position(screen, "● active")
        .map(|(x, _)| x)
        .unwrap_or_else(|| panic!("missing active pane marker: {screen:?}"))
}

#[test]
fn config_opens_on_rail_previews_sections_and_handles_boundaries() {
    let fixture = configured_fixture("config-rail-contract");
    insert_project_configuration(&fixture, "theme", "16-color");
    let mut pty = spawn_tui(&fixture, 120, 34);
    wait_for(&mut pty, "Quick Start");
    let initial = open_config(&mut pty);
    assert!(
        active_x(&initial) < 24,
        "wide /config must open with the left rail focused: {initial:?}"
    );

    pty.write("\x1b[B").unwrap();
    let approvals = wait_for(&mut pty, "Permission mode");
    assert!(
        active_x(&approvals) < 24,
        "Down previews the next section while keeping rail focus: {approvals:?}"
    );

    pty.write("\x1b[F").unwrap();
    let diagnostics = wait_for(&mut pty, "Debug Log");
    assert!(
        active_x(&diagnostics) < 24,
        "End jumps to the final rail section without leaving rail focus: {diagnostics:?}"
    );
    assert!(
        !diagnostics.contains("Custom Keys")
            && !diagnostics.contains("Orphaned Extension Settings"),
        "clean diagnostics hides empty orphaned-key sections: {diagnostics:?}"
    );

    pty.write("\x1b[Z").unwrap();
    let appearance = wait_for(&mut pty, "Color theme");
    assert!(
        active_x(&appearance) < 24,
        "Shift+Tab returns from diagnostics to appearance in the rail: {appearance:?}"
    );
    pty.write("\x1b[C").unwrap();
    let body = wait_for_screen(
        &mut pty,
        |screen| text_position(screen, "● active").is_some_and(|(x, _)| x > 24),
        "Right enters the appearance body",
    );
    pty.write("\x1b[D").unwrap();
    let rail = wait_for_screen(
        &mut pty,
        |screen| text_position(screen, "● active").is_some_and(|(x, _)| x < 24),
        "Left at the first appearance choice returns to the rail",
    );
    assert!(
        rail.contains("Color theme"),
        "Left at the first choice must not trap the user in the body: {rail:?}"
    );
    assert!(
        body.contains("Color theme"),
        "appearance body renders before the boundary check: {body:?}"
    );
}

#[test]
fn config_extensions_are_inline_and_diagnostics_only_show_orphans_when_present() {
    let fixture = TestFixture::new("config-extensions-contract");
    fixture.install_mock_provider("http://127.0.0.1:9");
    fixture.configure_model_blocking("mock/m1");
    insert_project_configuration(&fixture, "ext.ghost.flag", "true");
    let mut pty = spawn_tui(&fixture, 120, 34);
    let startup = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Quick Start") || screen.contains("unknown key"),
        "startup with an orphaned extension key",
    );
    assert!(
        startup.contains("Quick Start"),
        "orphaned extension keys must not prevent TUI startup: {startup:?}"
    );
    let initial = open_config(&mut pty);
    assert!(
        active_x(&initial) < 24,
        "config opens on the rail before extension navigation: {initial:?}"
    );
    for _ in 0..4 {
        pty.write("\x1b[B").unwrap();
    }
    let extensions = wait_for(&mut pty, "Add your own extension");
    for needle in [
        "openai",
        "anthropic",
        "openrouter",
        "gemini",
        "web_fetch",
        "web_search",
        "user_agent",
        "default_limit",
    ] {
        assert!(
            extensions.contains(needle),
            "single-page extensions view missing {needle}: {extensions:?}"
        );
    }
    assert!(
        extensions.contains("https://api.openai.com/v1")
            || extensions.contains("Provider")
            || extensions.contains("base URL"),
        "selecting or rendering providers should expose metadata on the same page: {extensions:?}"
    );

    pty.write("\x1b[F").unwrap();
    let diagnostics = wait_for(&mut pty, "Debug Log");
    assert!(
        diagnostics.contains("Orphaned Extension Settings"),
        "orphaned ext keys render under the accurate section title: {diagnostics:?}"
    );
    assert!(
        diagnostics.contains("ext.ghost.flag"),
        "orphaned ext key row is visible: {diagnostics:?}"
    );
    assert!(
        !diagnostics.contains("Custom Keys"),
        "old Custom Keys label is removed: {diagnostics:?}"
    );
}

#[test]
fn markdown_table_cjk_selection_copies_exact_source_boundaries() {
    let target = "解决“节省代币 vs 验证输出”";
    let reply = format!(
        "Here is the table.\n\n| 说明 | 值 |\n|---|---|\n| **粗体**词，`code` {target} tail | x |\n"
    );
    let (_fixture, _server, mut pty) = spawn_reply_session("cjk-table-copy", &reply, 120, 34);
    wait_for(&mut pty, target);
    let copied = copy_visible_target(&mut pty, target);
    assert_eq!(
        copied, target,
        "CJK Markdown table selection must copy exact visual/source boundaries"
    );
}

#[test]
fn markdown_zero_width_tab_link_and_gutter_selection_copy_exact_boundaries() {
    let reply = concat!(
        "- GUTTER_TARGET rest\n",
        "- 👨‍👩‍👧‍👦 family EMOJI_TARGET\n",
        "- cafe\u{301} COMBINING_TARGET\n",
        "- `a\tb` TAB_TARGET\n",
        "- [label](https://example.com) LINK_TARGET\n",
        "\n### straße HEADING_TARGET\n",
    );
    let (_fixture, _server, mut pty) =
        spawn_reply_session("markdown-copy-boundaries", reply, 120, 34);
    wait_for(&mut pty, "HEADING_TARGET");
    for target in [
        "GUTTER_TARGET",
        "EMOJI_TARGET",
        "COMBINING_TARGET",
        "TAB_TARGET",
        "LINK_TARGET",
        "HEADING_TARGET",
    ] {
        let copied = copy_visible_target(&mut pty, target);
        assert_eq!(
            copied, target,
            "selection after markdown gutters, zero-width characters, tabs, and links copies exact boundaries"
        );
    }
    assert_eq!(copy_visible_target(&mut pty, "a    b"), "a\tb");
    assert_eq!(copy_visible_target(&mut pty, "STRASSE"), "straße");
}

#[test]
fn wrapped_table_continuation_selection_copies_text() {
    let long_cell = concat!(
        "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi ",
        "omicron pi rho sigma tau upsilon phi chi psi omega zzWRAPTOKEN trailing"
    );
    let reply = format!("| 说明 | 值 |\n|---|---|\n| {long_cell} | x |\n");
    let (_fixture, _server, mut pty) = spawn_reply_session("wrapped-table-copy", &reply, 72, 34);
    wait_for(&mut pty, "zzWRAPTOKEN");
    let screen = pty.screen_text();
    let (_, alpha_row) = text_position(&screen, "alpha beta")
        .unwrap_or_else(|| panic!("first table cell row visible: {screen:?}"));
    let (_, token_row) = text_position(&screen, "zzWRAPTOKEN")
        .unwrap_or_else(|| panic!("wrapped table token visible: {screen:?}"));
    assert!(
        token_row > alpha_row,
        "copy fixture wraps the long cell onto a continuation row: {screen:?}"
    );
    let copied = copy_visible_target(&mut pty, "zzWRAPTOKEN");
    assert_eq!(
        copied, "zzWRAPTOKEN",
        "wrapped table continuation rows remain copyable"
    );
}
