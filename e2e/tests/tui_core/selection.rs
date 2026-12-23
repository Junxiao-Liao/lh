use lh_e2e::mock_llm::MockChatServer;
use lh_e2e::pty::{
    copy_visible_target, mouse_drag, status_line, take_copied_text, text_position, wait_for,
    wait_for_screen,
};
use unicode_width::UnicodeWidthStr;

use super::{configured_fixture, spawn_reply_session};

#[test]
fn markdown_table_cjk_selection_copies_exact_source_boundaries() {
    let target = "解决“节省代币 vs 验证输出”";
    let reply = format!(
        "Here is the table.\n\n| 说明 | 值 |\n|---|---|\n| **粗体**词，`code` {target} tail | x |\n"
    );
    let (_fixture, _server, mut pty) = spawn_reply_session("cjk-table-copy", &reply, 120, 34);
    wait_for(&mut pty, target);
    assert_eq!(copy_visible_target(&mut pty, target), target);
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
        assert_eq!(copy_visible_target(&mut pty, target), target);
    }
    assert_eq!(copy_visible_target(&mut pty, "a    b"), "a\tb");
    assert_eq!(copy_visible_target(&mut pty, "STRASSE"), "straße");
}

#[test]
fn wrapped_table_continuation_and_combining_marks_copy_exact_text() {
    let long_cell = concat!(
        "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi ",
        "omicron pi rho sigma tau upsilon phi chi psi omega zzWRAPTOKEN trailing"
    );
    let reply = format!("| 说明 | 值 |\n|---|---|\n| {long_cell} | x |\n");
    let (_fixture, _server, mut pty) = spawn_reply_session("wrapped-table-copy", &reply, 72, 34);
    wait_for(&mut pty, "zzWRAPTOKEN");
    let screen = pty.screen_text();
    let (_, alpha_row) = text_position(&screen, "alpha beta").unwrap();
    let (_, token_row) = text_position(&screen, "zzWRAPTOKEN").unwrap();
    assert!(token_row > alpha_row);
    assert_eq!(copy_visible_target(&mut pty, "zzWRAPTOKEN"), "zzWRAPTOKEN");

    let server = MockChatServer::start(vec!["pre cafe\u{301} latte post"]);
    let pty = lh_e2e::fixtures::TestFixture::new("combining-copy");
    pty.configured_mock_server(&server.base_url());
    let mut term = pty.spawn_tui(80, 24);
    wait_for(&mut term, "Quick Start");
    term.write("SHOW_COMBINING\r").unwrap();
    let screen = wait_for_screen(
        &mut term,
        |s| s.contains("latte") && !status_line(s).contains("running"),
        "combining mark",
    );
    assert_eq!(copy_visible_target(&mut term, "latte"), "latte");
    let (mark_x, mark_row) = text_position(&screen, "cafe").unwrap();
    let _ = term.take_osc52_payloads();
    mouse_drag(
        &mut term,
        mark_x,
        mark_row,
        mark_x + UnicodeWidthStr::width("cafe"),
        mark_row,
    );
    assert_eq!(take_copied_text(&mut term), "cafe\u{301}");
}

#[test]
fn bounded_mouse_selection_config_welcome_and_completion_stay_in_bounds() {
    let fixture = configured_fixture("bounded-config-rail");
    let mut pty = fixture.spawn_tui(120, 34);
    let welcome = wait_for(&mut pty, "Quick Start");
    let (model_x, model_y) = welcome
        .lines()
        .enumerate()
        .find_map(|(row, line)| {
            (line.contains("/model") && line.contains("/tree")).then(|| {
                let byte = line.find("/model").unwrap();
                (UnicodeWidthStr::width(&line[..byte]) + 1, row + 1)
            })
        })
        .unwrap();
    let _ = pty.take_osc52_payloads();
    mouse_drag(&mut pty, model_x, model_y, 96, model_y + 2);
    let left_col = take_copied_text(&mut pty);
    assert!(left_col.contains("/model") && !left_col.contains("/tree"));

    pty.write("/conf").unwrap();
    wait_for_screen(
        &mut pty,
        |s| s.contains("Commands") && s.contains("/config"),
        "completion popup",
    );
    pty.write("\t").unwrap();
    wait_for_screen(
        &mut pty,
        |s| !s.contains("Commands") && s.contains("/config"),
        "Tab accept /config",
    );
    pty.write("\r").unwrap();
    let screen = wait_for(&mut pty, "Model & Effort Cascade");
    let (models_y, models_line) = screen
        .lines()
        .enumerate()
        .find_map(|(row, line)| line.contains("▶ Models").then_some((row + 1, line)))
        .unwrap();
    let models_x = UnicodeWidthStr::width(&models_line[..models_line.find("Models").unwrap()]) + 1;
    let editing_y = screen
        .lines()
        .enumerate()
        .find_map(|(row, line)| line.contains("  Editing").then_some(row + 1))
        .unwrap();
    let _ = pty.take_osc52_payloads();
    mouse_drag(&mut pty, models_x, models_y, 22, editing_y);
    let copied = take_copied_text(&mut pty);
    assert!(
        copied.contains("Models")
            && copied.contains("Editing")
            && !copied.contains('│')
            && !copied.contains("Primary")
    );

    let (primary_x, primary_y) = text_position(&screen, "Primary").unwrap();
    let _ = pty.take_osc52_payloads();
    mouse_drag(&mut pty, primary_x, primary_y, 118, primary_y + 2);
    let right = take_copied_text(&mut pty);
    assert!(right.contains("Primary") && !right.contains('│') && !right.contains("Approvals"));

    let menu_fixture = lh_e2e::fixtures::TestFixture::new("bounded-menu");
    let server = MockChatServer::start(vec!["MENU_HIDDEN_REPLY"]);
    menu_fixture.configured_mock_server(&server.base_url());
    let mut mp = menu_fixture.spawn_tui(100, 30);
    wait_for(&mut mp, "Quick Start");
    mp.write("MENU_HIDDEN_PROMPT\r").unwrap();
    wait_for_screen(
        &mut mp,
        |s| s.contains("MENU_HIDDEN_REPLY") && !status_line(s).contains("running"),
        "menu reply",
    );
    mp.write("/").unwrap();
    let popup = wait_for_screen(
        &mut mp,
        |s| s.contains("Commands") && s.contains("/config"),
        "popup",
    );
    let (cx, cy) = text_position(&popup, "/config").unwrap();
    let _ = mp.take_osc52_payloads();
    mouse_drag(&mut mp, cx, cy, (cx + 24).min(96), cy + 2);
    let menu_copy = take_copied_text(&mut mp);
    assert!(
        menu_copy.contains("/config")
            && !menu_copy.contains("MENU_HIDDEN_REPLY")
            && !menu_copy.contains('│')
    );
}
