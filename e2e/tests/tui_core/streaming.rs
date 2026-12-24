use std::time::Duration;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{GatedStreamingChatServer, MockChatServer};
use lh_e2e::pty::{
    mouse_click, mouse_wheel_up, status_line, text_position, wait_for, wait_for_screen,
};

#[test]
fn transcript_scroll_stays_pinned_during_streaming_and_bottom_button_jumps_back() {
    let fixture = TestFixture::new("transcript-scroll-pin");
    let first_chunk = (1..=30)
        .map(|i| format!("STREAM_HEAD_{i:02}"))
        .collect::<Vec<_>>()
        .join("\n");
    let second_chunk = format!(
        "\n{}",
        (1..=15)
            .map(|i| format!("STREAM_TAIL_{i:02}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let (server, release_tx) = GatedStreamingChatServer::start(
        &first_chunk,
        &second_chunk,
        "FOLLOWUP_BOTTOM_MARKER".to_owned(),
    );
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(100, 24);
    wait_for(&mut pty, "Quick Start");
    pty.write("START_STREAM\r").unwrap();
    let streaming = wait_for_screen(
        &mut pty,
        |s| s.contains("STREAM_HEAD_30") && status_line(s).contains("running"),
        "streaming start",
    );
    let (scroll_x, scroll_y) = text_position(&streaming, "STREAM_HEAD_30").unwrap();
    for _ in 0..12 {
        mouse_wheel_up(&mut pty, scroll_x, scroll_y);
    }
    let stability = std::cell::RefCell::new((None::<usize>, 0usize));
    pty.wait_for_condition(
        |pty| {
            let screen = pty.screen_text();
            let row = screen
                .lines()
                .enumerate()
                .find_map(|(i, l)| l.contains("STREAM_HEAD_05").then_some(i));
            let mut state = stability.borrow_mut();
            match (state.0, row) {
                (Some(prev), Some(curr)) if prev == curr => state.1 += 1,
                _ => {
                    state.0 = row;
                    state.1 = 0;
                }
            }
            state.1 >= 4
                && row.is_some()
                && screen.contains("Jump to bottom")
                && status_line(&screen).contains("running")
        },
        "scroll pinned while streaming",
        Duration::from_secs(8),
    )
    .unwrap();
    let pinned_row = text_position(&pty.screen_text(), "STREAM_HEAD_05")
        .unwrap()
        .1;
    release_tx.send(()).unwrap();
    let after = wait_for_screen(
        &mut pty,
        |s| !status_line(s).contains("running") && s.contains("Jump to bottom"),
        "stream done while scrolled",
    );
    assert_eq!(
        text_position(&after, "STREAM_HEAD_05").unwrap().1,
        pinned_row
    );
    assert!(!after.contains("STREAM_TAIL_15"));
    let (bx, by) = text_position(&after, "Jump to bottom").unwrap();
    mouse_click(&mut pty, bx, by);
    wait_for_screen(
        &mut pty,
        |s| s.contains("STREAM_TAIL_15") && !s.contains("Jump to bottom"),
        "jump to bottom",
    );
    for _ in 0..8 {
        mouse_wheel_up(&mut pty, scroll_x, scroll_y);
    }
    wait_for_screen(
        &mut pty,
        |s| s.contains("Jump to bottom") && !s.contains("STREAM_TAIL_15"),
        "scroll up again",
    );
    pty.write("SECOND_PROMPT\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| {
            s.contains("FOLLOWUP_BOTTOM_MARKER")
                && !s.contains("Jump to bottom")
                && !status_line(s).contains("running")
        },
        "submit jumps back",
    );
}

#[test]
fn markdown_table_wraps_and_multibyte_boundaries_do_not_crash() {
    let fixture = TestFixture::new("markdown-table-wrap");
    let server = MockChatServer::start(vec![
        "| Col | Details |\n| --- | --- |\n| alpha | TABLE_CELL_START this long table cell explains rendering behavior across multiple wrapped lines TABLE_CELL_END |",
    ]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(72, 24);
    wait_for(&mut pty, "Quick Start");
    pty.write("SHOW_TABLE\r").unwrap();
    let screen = wait_for_screen(
        &mut pty,
        |s| {
            s.contains("TABLE_CELL_START")
                && s.contains("TABLE_CELL_END")
                && !status_line(s).contains("running")
        },
        "wrapped table",
    );
    let table_lines: Vec<&str> = screen.lines().filter(|l| l.contains('│')).collect();
    assert!(table_lines.len() >= 3 && table_lines.iter().all(|l| !l.contains('…')));
    drop(pty);

    let unicode = TestFixture::new("unicode-markdown-crash");
    let us = MockChatServer::start(vec!["— leading ✓  😀 `code`—tail **bold**→end"]);
    unicode.configured_mock_server(&us.base_url());
    let mut up = unicode.spawn_tui(80, 24);
    wait_for(&mut up, "Quick Start");
    up.write("UNICODE_MARKDOWN\r").unwrap();
    wait_for_screen(
        &mut up,
        |s| {
            s.contains("— leading")
                && s.contains("✓")
                && s.contains("😀")
                && s.contains("—tail")
                && s.contains("→end")
                && !status_line(s).contains("running")
        },
        "unicode markdown",
    );
}
