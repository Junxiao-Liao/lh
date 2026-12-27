use std::{
    io::{Read, Write},
    time::{Duration, Instant},
};

use lh_e2e::fixtures::{TestFixture, isolated_env_pairs};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::wait_for_visible;
use portable_pty::{CommandBuilder, ExitStatus, PtySize, native_pty_system};

const PROMPT: &str = "keep this question";

fn read_until(terminal: &mut impl Read, expected: &str) {
    let mut screen =
        vt100::Parser::new(vt100::Parser::DEFAULT_ROWS, vt100::Parser::DEFAULT_COLS, 0);
    let mut bytes = [0u8; 8192];
    while !screen.screen().contents().contains(expected) {
        let count = terminal.read(&mut bytes).unwrap();
        assert!(count > 0, "lh ended before it showed {expected:?}");
        screen.process(&bytes[..count]);
    }
}

fn close_the_terminal_during_a_turn(fixture: &TestFixture, server: &MockLlmServer) -> ExitStatus {
    let pair = native_pty_system().openpty(PtySize::default()).unwrap();
    let mut command = CommandBuilder::new(lh_e2e::lh_bin());
    command.cwd(&fixture.root);
    command.env("TERM", "xterm-256color");
    for (name, value) in isolated_env_pairs(&fixture.home) {
        command.env(name, value);
    }
    let mut lh = pair.slave.spawn_command(command).unwrap();
    drop(pair.slave);
    let mut output = pair.master.try_clone_reader().unwrap();
    let mut keys = pair.master.take_writer().unwrap();
    read_until(&mut output, "ask anything");
    keys.write_all(PROMPT.as_bytes()).unwrap();
    read_until(&mut output, PROMPT);
    keys.write_all(b"\r").unwrap();
    server.wait_for_request(Duration::from_secs(10));
    drop((output, keys, pair.master));
    let closed = Instant::now();
    loop {
        if let Some(status) = lh.try_wait().unwrap() {
            return status;
        }
        assert!(
            closed.elapsed() < Duration::from_secs(5),
            "lh still runs after its terminal was closed"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn closing_the_terminal_ends_lh_cleanly_and_keeps_the_session() {
    let fixture = TestFixture::new("closed-terminal");
    let server = MockLlmServer::start_texts(vec![MockTurnReply::Text {
        text: "too late".to_owned(),
        delay_ms: 60_000,
    }]);
    fixture.configured_mock_server(&server.base_url());
    let status = close_the_terminal_during_a_turn(&fixture, &server);
    assert!(status.success(), "{status:?}");
    let mut resumed = fixture.spawn_tui_with_args(&["resume", "--last"], &[], 80, 24);
    wait_for_visible(&mut resumed, PROMPT);
}
