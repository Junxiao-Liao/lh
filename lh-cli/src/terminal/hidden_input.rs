use std::io::{self, BufRead, IsTerminal, Write};

use crossterm::{
    event,
    terminal::{disable_raw_mode, enable_raw_mode},
};

use super::{
    key::{Input, Key},
    key_decode::decode,
};

struct WithoutEcho;

impl WithoutEcho {
    fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        Ok(Self)
    }
}

impl Drop for WithoutEcho {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = writeln!(io::stderr().lock());
    }
}

pub fn read_secret(prompt: &str) -> io::Result<Option<String>> {
    if io::stdin().is_terminal() {
        return read_hidden_line(prompt);
    }
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    Ok(Some(line))
}

fn read_hidden_line(prompt: &str) -> io::Result<Option<String>> {
    let _without_echo = WithoutEcho::enter()?;
    let mut stderr = io::stderr().lock();
    write!(stderr, "{prompt}")?;
    stderr.flush()?;
    drop(stderr);
    let mut line = String::new();
    loop {
        match decode(event::read()?) {
            Some(Input::Key(Key::Enter | Key::Ctrl('j'))) => return Ok(Some(line)),
            Some(Input::Key(Key::Esc | Key::Ctrl('c' | 'd'))) => return Ok(None),
            Some(Input::Key(Key::Backspace)) => {
                line.pop();
            }
            Some(Input::Key(Key::Char(character))) => line.push(character),
            Some(Input::Paste(text)) => line.push_str(&text),
            _ => {}
        }
    }
}
