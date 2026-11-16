//! The notification emitter: an OSC 9 desktop notification with a bell
//! fallback. A notification never replaces the visible status.

use std::io::{self, Write};

pub fn emit(message: &str) -> io::Result<()> {
    let mut stdout = io::stdout();
    let sanitized: String = message.chars().filter(|c| !c.is_control()).collect();
    // OSC 9 ; message ST, then BEL for terminals without OSC 9.
    write!(stdout, "\x1b]9;{sanitized}\x1b\\")?;
    write!(stdout, "\x07")?;
    stdout.flush()
}