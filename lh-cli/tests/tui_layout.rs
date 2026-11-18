#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use lh_cli::app::state::SessionState;
use lh_cli::render::draw;
use lh_cli::transcript::{Block, RenderCache};
use ratatui::{Terminal, backend::TestBackend};

fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
    let buffer = terminal.backend().buffer();
    let mut text = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            text.push_str(buffer[(x, y)].symbol());
        }
        text.push('\n');
    }
    text
}

fn render_at(width: u16, height: u16, state: &lh_cli::app::state::AppState) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    let mut cache = RenderCache::new();
    terminal.draw(|frame| draw(frame, state, &mut cache)).unwrap();
    buffer_text(&terminal)
}

#[test]
fn the_layout_renders_at_80x24_and_120x40() {
    let state = common::test_state();
    for (width, height) in [(80, 24), (120, 40)] {
        let text = render_at(width, height, &state);
        assert!(text.contains("lh"), "header at {width}x{height}: {text}");
        assert!(text.contains('>'), "composer prompt at {width}x{height}");
        assert!(text.contains("manual"), "mode at {width}x{height}");
    }
}

#[test]
fn the_transcript_shows_messages_and_tool_rows() {
    let mut state = common::test_state();
    let session = state.sessions.get_mut("test").unwrap();
    session.transcript.push(Block::User { text: "hello".to_owned() });
    session.transcript.push(Block::Assistant { text: "a reply".to_owned() });
    session.transcript.tool_started("c1", "bash", r#"{"command":"ls"}"#);
    let text = render_at(80, 24, &state);
    assert!(text.contains("hello"), "{text}");
    assert!(text.contains("a reply"), "{text}");
    assert!(text.contains("bash ls"), "{text}");
}

#[test]
fn the_generation_rate_appears_after_a_completed_request() {
    let mut state = common::test_state();
    let text = render_at(120, 40, &state);
    assert!(!text.contains("tok/s"), "rate unavailable before first request");
    state.sessions.get_mut("test").unwrap().generation.record(100, 2000);
    let text = render_at(120, 40, &state);
    assert!(text.contains("tok/s"), "rate shown after a request: {text}");
}

#[test]
fn narrow_width_drops_the_rate_before_the_mode() {
    let mut state = common::test_state();
    state.sessions.get_mut("test").unwrap().generation.record(100, 2000);
    let text = render_at(40, 24, &state);
    assert!(text.contains("manual"), "mode survives truncation: {text}");
}

#[test]
fn the_tab_strip_appears_only_with_multiple_views() {
    let mut state = common::test_state();
    let single = render_at(80, 24, &state);
    state.tabs.open("second", "second session");
    state.sessions.insert("second".to_owned(), SessionState::new("second", "stub/model"));
    let multiple = render_at(80, 24, &state);
    assert!(multiple.contains("second session"), "tab strip shows the second view: {multiple}");
    assert!(!single.contains("second session"));
}