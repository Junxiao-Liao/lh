#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs::File,
    io::{self, Read, Write},
    os::fd::AsFd,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use unicode_width::UnicodeWidthChar;

use nix::{
    fcntl::{FcntlArg, FdFlag, OFlag, fcntl},
    poll::{PollFd, PollFlags, PollTimeout, poll},
    pty::{Winsize, openpty},
};

pub struct Pty {
    master: File,
    child: Child,
    screen: TerminalScreen,
}

impl Pty {
    #[allow(dead_code)]
    pub fn spawn(
        program: &str,
        args: &[&str],
        envs: &[(&str, &str)],
        cwd: &Path,
    ) -> io::Result<Pty> {
        Self::spawn_sized(program, args, envs, cwd, 80, 24)
    }

    pub fn spawn_sized(
        program: &str,
        args: &[&str],
        envs: &[(&str, &str)],
        cwd: &Path,
        cols: u16,
        rows: u16,
    ) -> io::Result<Pty> {
        let winsize = Winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let pty = openpty(&winsize, None).map_err(io::Error::from)?;
        let flags = OFlag::from_bits_truncate(
            fcntl(&pty.master, FcntlArg::F_GETFL).map_err(io::Error::from)?,
        );
        fcntl(&pty.master, FcntlArg::F_SETFL(flags | OFlag::O_NONBLOCK))
            .map_err(io::Error::from)?;
        fcntl(&pty.master, FcntlArg::F_SETFD(FdFlag::FD_CLOEXEC)).map_err(io::Error::from)?;
        fcntl(&pty.slave, FcntlArg::F_SETFD(FdFlag::FD_CLOEXEC)).map_err(io::Error::from)?;

        let stdin = Stdio::from(pty.slave.try_clone()?);
        let stdout = Stdio::from(pty.slave.try_clone()?);
        let stderr = Stdio::from(pty.slave);
        let mut command = Command::new(program);
        command
            .args(args)
            .current_dir(cwd)
            .stdin(stdin)
            .stdout(stdout)
            .stderr(stderr);
        for (key, value) in envs {
            command.env(key, value);
        }
        let child = command.spawn()?;
        Ok(Pty {
            master: File::from(pty.master),
            child,
            screen: TerminalScreen::new(cols as usize, rows as usize),
        })
    }

    pub fn write(&mut self, data: &str) -> io::Result<()> {
        self.master.write_all(data.as_bytes())
    }

    pub fn read_until(&mut self, needle: &str, timeout: Duration) -> io::Result<String> {
        self.wait_for_screen(|screen| screen.contains(needle), needle, timeout)
    }

    pub fn wait_for_screen(
        &mut self,
        predicate: impl Fn(&str) -> bool,
        description: &str,
        timeout: Duration,
    ) -> io::Result<String> {
        let deadline = Instant::now() + timeout;
        let mut output = Vec::new();
        let mut buffer = [0u8; 4096];
        if predicate(&self.screen.text()) {
            return Ok(String::new());
        }
        while Instant::now() < deadline {
            match self.master.read(&mut buffer) {
                Ok(0) => self.wait_readable(deadline),
                Ok(read) => {
                    output.extend_from_slice(&buffer[..read]);
                    self.screen.push_bytes(&buffer[..read]);
                    if predicate(&self.screen.text()) {
                        return Ok(String::from_utf8_lossy(&output).into_owned());
                    }
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                    self.wait_readable(deadline);
                }
                Err(err) => return Err(err),
            }
        }
        let text = self.screen.text();
        let tail: String = text
            .chars()
            .rev()
            .take(6000)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("timed out waiting for {description:?}; visible output tail: {tail:?}"),
        ))
    }

    pub fn read_for(&mut self, window: Duration) -> String {
        let deadline = Instant::now() + window;
        let mut output = Vec::new();
        let mut buffer = [0u8; 4096];
        while Instant::now() < deadline {
            match self.master.read(&mut buffer) {
                Ok(0) => self.wait_readable(deadline),
                Ok(read) => {
                    output.extend_from_slice(&buffer[..read]);
                    self.screen.push_bytes(&buffer[..read]);
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                    self.wait_readable(deadline);
                }
                Err(_) => self.wait_readable(deadline),
            }
        }
        String::from_utf8_lossy(&output).to_string()
    }

    fn wait_readable(&self, deadline: Instant) {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return;
        }
        let timeout_ms = remaining.as_millis().min(50) as u16;
        let mut fds = [PollFd::new(self.master.as_fd(), PollFlags::POLLIN)];
        let _ = poll(&mut fds, PollTimeout::from(timeout_ms));
    }

    pub fn screen_text(&self) -> String {
        self.screen.text()
    }

    #[allow(dead_code)]
    pub fn take_osc52_payloads(&mut self) -> Vec<String> {
        self.screen.take_osc52_payloads()
    }

    #[allow(dead_code)]
    pub fn row_style(&self, row: usize) -> Vec<(Option<CellBg>, bool)> {
        self.screen
            .row_cells(row)
            .map(|cells| cells.iter().map(|cell| (cell.bg, cell.underline)).collect())
            .unwrap_or_default()
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.kill();
    }
}

#[allow(dead_code)]
pub fn strip_ansi(text: &str) -> String {
    let mut result = String::new();
    let mut chars = text.chars().peekable();
    while let Some(character) = chars.next() {
        if character == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for next in chars.by_ref() {
                    if next.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else if chars.peek() == Some(&']') {
                chars.next();
                for next in chars.by_ref() {
                    if next == '\x07' || next == '\\' {
                        break;
                    }
                }
            }
        } else if character != '\r' {
            result.push(character);
        }
    }
    result
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ParseState {
    Ground,
    Escape,
    Csi,
    Osc,
    OscEscape,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CellBg {
    Indexed(u8),
    Rgb(u8, u8, u8),
}

#[derive(Clone, Copy)]
struct Cell {
    ch: char,
    bg: Option<CellBg>,
    underline: bool,
}

impl Cell {
    fn blank() -> Self {
        Self {
            ch: ' ',
            bg: None,
            underline: false,
        }
    }
}

struct TerminalScreen {
    cols: usize,
    rows: usize,
    cells: Vec<Vec<Cell>>,
    cursor_row: usize,
    cursor_col: usize,
    state: ParseState,
    csi: String,
    osc: String,
    osc52_payloads: Vec<String>,
    pending: Vec<u8>,
    alternate_screen: bool,
    frame_text: Option<String>,
    pen_bg: Option<CellBg>,
    pen_underline: bool,
}

impl TerminalScreen {
    fn new(cols: usize, rows: usize) -> Self {
        Self {
            cols,
            rows,
            cells: vec![vec![Cell::blank(); cols]; rows],
            cursor_row: 0,
            cursor_col: 0,
            state: ParseState::Ground,
            csi: String::new(),
            osc: String::new(),
            osc52_payloads: Vec::new(),
            pending: Vec::new(),
            alternate_screen: false,
            frame_text: None,
            pen_bg: None,
            pen_underline: false,
        }
    }

    fn push_bytes(&mut self, bytes: &[u8]) {
        self.pending.extend_from_slice(bytes);
        let mut decoded = String::new();
        let mut consumed = 0usize;
        while consumed < self.pending.len() {
            match std::str::from_utf8(&self.pending[consumed..]) {
                Ok(text) => {
                    decoded.push_str(text);
                    consumed = self.pending.len();
                }
                Err(error) => {
                    let valid = error.valid_up_to();
                    if valid > 0 {
                        decoded.push_str(
                            std::str::from_utf8(&self.pending[consumed..consumed + valid]).unwrap(),
                        );
                        consumed += valid;
                    } else if error.error_len().is_some() {
                        decoded.push('\u{fffd}');
                        consumed += error.error_len().unwrap_or(1);
                    } else {
                        break;
                    }
                }
            }
        }
        self.pending.drain(..consumed);
        for ch in decoded.chars() {
            self.push_char(ch);
        }
    }

    fn push_char(&mut self, ch: char) {
        match self.state {
            ParseState::Ground => match ch {
                '\x1b' => self.state = ParseState::Escape,
                '\r' => self.cursor_col = 0,
                '\n' => self.line_feed(),
                '\x08' => self.cursor_col = self.cursor_col.saturating_sub(1),
                '\x07' => {}
                ch if ch.is_control() => {}
                ch => self.put_char(ch),
            },
            ParseState::Escape => {
                if ch == '[' {
                    self.csi.clear();
                    self.state = ParseState::Csi;
                } else if ch == ']' {
                    self.osc.clear();
                    self.state = ParseState::Osc;
                } else if ch == 'c' {
                    self.clear_all();
                    self.cursor_row = 0;
                    self.cursor_col = 0;
                    self.state = ParseState::Ground;
                } else if ch == '7' || ch == '8' || ch == 'D' || ch == 'M' || ch == 'E' {
                    if ch == 'D' || ch == 'E' {
                        self.line_feed();
                    }
                    self.state = ParseState::Ground;
                } else if ch.is_ascii_alphabetic() {
                    self.state = ParseState::Ground;
                }
            }
            ParseState::Csi => {
                if ('\x40'..='\x7e').contains(&ch) {
                    let command = self.csi.clone();
                    self.apply_csi(&command, ch);
                    self.state = ParseState::Ground;
                } else {
                    self.csi.push(ch);
                }
            }
            ParseState::Osc => {
                if ch == '\x07' {
                    self.finish_osc();
                    self.state = ParseState::Ground;
                } else if ch == '\x1b' {
                    self.state = ParseState::OscEscape;
                } else {
                    self.osc.push(ch);
                }
            }
            ParseState::OscEscape => {
                if ch == '\\' {
                    self.finish_osc();
                    self.state = ParseState::Ground;
                } else {
                    self.osc.push(ch);
                    self.state = ParseState::Osc;
                }
            }
        }
    }

    fn finish_osc(&mut self) {
        if let Some(payload) = self.osc.strip_prefix("52;c;") {
            self.osc52_payloads.push(payload.to_owned());
        }
        self.osc.clear();
    }

    #[allow(dead_code)]
    fn take_osc52_payloads(&mut self) -> Vec<String> {
        std::mem::take(&mut self.osc52_payloads)
    }

    fn put_char(&mut self, ch: char) {
        let width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if width == 0 || self.cursor_row >= self.rows || self.cursor_col >= self.cols {
            return;
        }
        let pen = Cell {
            ch,
            bg: self.pen_bg,
            underline: self.pen_underline,
        };
        self.cells[self.cursor_row][self.cursor_col] = pen;
        if width == 2 && self.cursor_col + 1 < self.cols {
            self.cells[self.cursor_row][self.cursor_col + 1] = Cell {
                ch: ' ',
                bg: self.pen_bg,
                underline: self.pen_underline,
            };
        }
        self.cursor_col += width;
        if self.cursor_col >= self.cols {
            self.cursor_col = self.cols.saturating_sub(1);
        }
    }

    fn line_feed(&mut self) {
        self.cursor_row += 1;
        if self.cursor_row >= self.rows {
            self.cells.remove(0);
            self.cells.push(vec![Cell::blank(); self.cols]);
            self.cursor_row = self.rows - 1;
        }
    }

    fn apply_sgr(&mut self, params: &str) {
        let parts: Vec<&str> = params.split(';').collect();
        if parts.len() == 1 && parts[0].is_empty() {
            self.pen_bg = None;
            self.pen_underline = false;
            return;
        }
        let mut index = 0usize;
        while index < parts.len() {
            let value = parts[index].parse::<usize>().unwrap_or(0);
            match value {
                0 => {
                    self.pen_bg = None;
                    self.pen_underline = false;
                }
                4 => self.pen_underline = true,
                24 => self.pen_underline = false,
                49 => self.pen_bg = None,
                40..=47 => self.pen_bg = Some(CellBg::Indexed((value - 40) as u8)),
                100..=107 => self.pen_bg = Some(CellBg::Indexed((value - 100 + 8) as u8)),
                48 => {
                    let mode = parts
                        .get(index + 1)
                        .and_then(|part| part.parse::<usize>().ok())
                        .unwrap_or(0);
                    if mode == 5 {
                        if let Some(n) = parts
                            .get(index + 2)
                            .and_then(|part| part.parse::<u8>().ok())
                        {
                            self.pen_bg = Some(CellBg::Indexed(n));
                        }
                        index += 2;
                    } else if mode == 2 {
                        let channel = |offset: usize| {
                            parts
                                .get(index + offset)
                                .and_then(|part| part.parse::<u8>().ok())
                                .unwrap_or(0)
                        };
                        self.pen_bg = Some(CellBg::Rgb(channel(2), channel(3), channel(4)));
                        index += 4;
                    }
                }
                _ => {}
            }
            index += 1;
        }
    }

    fn apply_csi(&mut self, params: &str, final_ch: char) {
        let private = params.starts_with('?');
        let clean = params.trim_start_matches(['?', '>', '=']);
        let values: Vec<usize> = clean
            .split(';')
            .map(|part| {
                part.parse::<usize>()
                    .unwrap_or(if part.is_empty() { 1 } else { 0 })
            })
            .collect();
        let first = values.first().copied().unwrap_or(1);
        if private && first == 1049 && matches!(final_ch, 'h' | 'l') {
            self.alternate_screen = final_ch == 'h';
            self.frame_text = None;
            self.clear_all();
            self.cursor_row = 0;
            self.cursor_col = 0;
            return;
        }
        if private && first == 25 && matches!(final_ch, 'h' | 'l') {
            self.frame_text = Some(self.live_text());
            return;
        }
        match final_ch {
            'm' => self.apply_sgr(params),
            'H' | 'f' => {
                self.cursor_row = first.saturating_sub(1).min(self.rows - 1);
                self.cursor_col = values
                    .get(1)
                    .copied()
                    .unwrap_or(1)
                    .saturating_sub(1)
                    .min(self.cols - 1);
            }
            'A' => self.cursor_row = self.cursor_row.saturating_sub(first.max(1)),
            'B' => self.cursor_row = (self.cursor_row + first.max(1)).min(self.rows - 1),
            'C' => self.cursor_col = (self.cursor_col + first.max(1)).min(self.cols - 1),
            'D' => self.cursor_col = self.cursor_col.saturating_sub(first.max(1)),
            'G' | '`' => self.cursor_col = first.saturating_sub(1).min(self.cols - 1),
            'd' => self.cursor_row = first.saturating_sub(1).min(self.rows - 1),
            'J' => match first {
                2 | 3 => self.clear_all(),
                1 => self.clear_to_cursor(),
                _ => self.clear_from_cursor(),
            },
            'K' => match first {
                2 => self.clear_line(),
                1 => self.clear_line_start(),
                _ => self.clear_line_end(),
            },
            'X' => {
                for col in self.cursor_col..(self.cursor_col + first).min(self.cols) {
                    self.cells[self.cursor_row][col] = Cell::blank();
                }
            }
            'S' => {
                for _ in 0..first {
                    self.cells.remove(0);
                    self.cells.push(vec![Cell::blank(); self.cols]);
                }
            }
            'T' => {
                for _ in 0..first {
                    self.cells.pop();
                    self.cells.insert(0, vec![Cell::blank(); self.cols]);
                }
            }
            _ => {}
        }
    }

    fn clear_all(&mut self) {
        for row in &mut self.cells {
            row.fill(Cell::blank());
        }
    }

    fn clear_line(&mut self) {
        self.cells[self.cursor_row].fill(Cell::blank());
    }

    fn clear_line_end(&mut self) {
        for col in self.cursor_col..self.cols {
            self.cells[self.cursor_row][col] = Cell::blank();
        }
    }

    fn clear_line_start(&mut self) {
        for col in 0..=self.cursor_col.min(self.cols - 1) {
            self.cells[self.cursor_row][col] = Cell::blank();
        }
    }

    fn clear_from_cursor(&mut self) {
        self.clear_line_end();
        for row in self.cursor_row + 1..self.rows {
            self.cells[row].fill(Cell::blank());
        }
    }

    fn clear_to_cursor(&mut self) {
        self.clear_line_start();
        for row in 0..self.cursor_row {
            self.cells[row].fill(Cell::blank());
        }
    }

    fn text(&self) -> String {
        if self.alternate_screen {
            self.frame_text.clone().unwrap_or_default()
        } else {
            self.live_text()
        }
    }

    fn live_text(&self) -> String {
        self.cells
            .iter()
            .map(|row| {
                row.iter()
                    .map(|cell| cell.ch)
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn row_cells(&self, row: usize) -> Option<&[Cell]> {
        self.cells.get(row).map(Vec::as_slice)
    }
}
