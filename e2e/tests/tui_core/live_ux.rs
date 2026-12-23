use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::GatedStreamingChatServer;
use lh_e2e::pty::{mouse_click, status_line, text_position, wait_for, wait_for_screen};

use super::configured_fixture;

#[test]
fn brief_mode_live_thought_header_clicks_to_expand_and_persists_across_commit() {
    let fixture = TestFixture::new("live-thought-expand");
    let thinking = (1..=6)
        .map(|i| format!("LIVE_THOUGHT_LINE_{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let (server, release) = GatedStreamingChatServer::start_thinking(
        thinking,
        "FINAL_EXPANDED_ANSWER".to_owned(),
        "FOLLOWUP".to_owned(),
    );
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(100, 32);
    wait_for(&mut pty, "Quick Start");
    assert!(status_line(&pty.screen_text()).contains("brief"));

    pty.write("THINK_NOW\r").unwrap();
    let collapsed = wait_for_screen(
        &mut pty,
        |s| s.contains("▸ thought (") && status_line(s).contains("running"),
        "collapsed live thought header while streaming",
    );
    let (tx, ty) = text_position(&collapsed, "▸ thought (").unwrap();
    mouse_click(&mut pty, tx, ty);
    let expanded = wait_for_screen(
        &mut pty,
        |s| s.contains("▾ thinking") && s.contains("LIVE_THOUGHT_LINE_6"),
        "expanded live thinking body after click",
    );
    assert!(expanded.contains("LIVE_THOUGHT_LINE_1"));
    release.send(()).unwrap();
    let committed = wait_for_screen(
        &mut pty,
        |s| s.contains("FINAL_EXPANDED_ANSWER") && !status_line(s).contains("running"),
        "committed reply keeps thought expanded",
    );
    assert!(committed.contains("▾ thinking") && committed.contains("LIVE_THOUGHT_LINE_6"));
}

#[test]
fn legacy_word_delete_fallbacks_and_config_popup_keep_full_labels() {
    let fixture = configured_fixture("legacy-word-delete");
    let cases = [
        ("alpha beta gamma", "\x17", "X", "alpha beta X", "gammaX"),
        ("alpha beta gamma", "\x08", "X", "alpha beta X", "gammaX"),
        (
            "alpha beta gamma",
            "\x1b[1;5D\x1bd",
            "X",
            "alpha beta X",
            "Xgamma",
        ),
    ];
    for (initial, keys, inserted, expected, rejected) in cases {
        let mut pty = fixture.open_workspace();
        pty.write(initial).unwrap();
        wait_for(&mut pty, initial);
        pty.write(keys).unwrap();
        pty.write(inserted).unwrap();
        let screen = wait_for(&mut pty, expected);
        assert!(
            !screen.contains(rejected),
            "legacy fallback failed: {screen:?}"
        );
    }

    let mut pty = fixture.spawn_tui(120, 34);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    let config_screen = wait_for(&mut pty, "Model & Effort Cascade");
    for line in config_screen.lines() {
        assert!(
            !line.contains("…"),
            "unexpected ellipsis truncation in config: {line:?}"
        );
    }
}
