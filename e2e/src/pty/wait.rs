use std::time::{Duration, Instant};

use super::{
    harness::Pty,
    screen::{status_line, visible},
};

pub const DEFAULT_WAIT_TIMEOUT: Duration = Duration::from_secs(6);

pub fn wait_for(pty: &mut Pty, needle: &str) -> String {
    wait_for_screen(pty, |screen| screen.contains(needle), needle)
}

pub fn wait_for_visible(pty: &mut Pty, needle: &str) -> String {
    visible(&wait_for(pty, needle))
}

pub fn wait_for_screen(
    pty: &mut Pty,
    predicate: impl Fn(&str) -> bool,
    description: &str,
) -> String {
    pty.wait_for_screen(predicate, description, DEFAULT_WAIT_TIMEOUT)
        .unwrap_or_else(|error| panic!("{error}"));
    pty.screen_text()
}

pub fn submit_prompt(pty: &mut Pty, prompt: &str, reply: &str) {
    pty.write(&format!("{prompt}\r"))
        .unwrap_or_else(|error| panic!("failed to submit {prompt:?}: {error}"));
    wait_for_screen(
        pty,
        |screen| screen.contains(reply) && !status_line(screen).contains("running"),
        "prompt reply",
    );
}

pub fn write_command_once_input_settles(
    pty: &mut Pty,
    command: &str,
    predicate: impl Fn(&str) -> bool,
    description: &str,
) -> String {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        pty.write(&format!("{command}\r"))
            .unwrap_or_else(|error| panic!("failed to write command {command:?}: {error}"));
        if pty
            .wait_for_screen(&predicate, description, Duration::from_millis(1500))
            .is_ok()
        {
            return pty.screen_text();
        }
        assert!(Instant::now() < deadline, "{description}");
        pty.write(&"\x7f".repeat(40))
            .unwrap_or_else(|error| panic!("failed to clear command line: {error}"));
    }
}
