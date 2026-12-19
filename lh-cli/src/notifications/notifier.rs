use std::io::{self, Write};

pub fn emit(message: &str) -> io::Result<()> {
    let mut stdout = io::stdout();
    let sanitized: String = message.chars().filter(|c| !c.is_control()).collect();
    write!(stdout, "\x1b]9;{sanitized}\x1b\\")?;
    write!(stdout, "\x07")?;
    stdout.flush()
}
