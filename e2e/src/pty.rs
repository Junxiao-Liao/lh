use std::{
    io::{self, Read, Write},
    num::NonZeroU16,
    path::Path,
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};

pub struct Pty {
    _master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn portable_pty::Child + Send>,
    incoming: Receiver<Vec<u8>>,
    parser: vt100::Parser<ClipboardCallbacks>,
    frame_text: Option<String>,
    frame_scan_tail: Vec<u8>,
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
        let size = PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        };
        let pair = native_pty_system()
            .openpty(size)
            .map_err(io::Error::other)?;
        let mut command = CommandBuilder::new(program);
        command.args(args);
        command.cwd(cwd);
        for (key, value) in envs {
            command.env(key, value);
        }
        let child = pair
            .slave
            .spawn_command(command)
            .map_err(io::Error::other)?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().map_err(io::Error::other)?;
        let writer = pair.master.take_writer().map_err(io::Error::other)?;
        let (sender, incoming) = mpsc::channel();
        thread::spawn(move || {
            let mut buffer = [0u8; 8192];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(count) => {
                        if sender.send(buffer[..count].to_vec()).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        let rows = NonZeroU16::new(rows).unwrap_or(vt100::Parser::DEFAULT_ROWS);
        let cols = NonZeroU16::new(cols).unwrap_or(vt100::Parser::DEFAULT_COLS);
        Ok(Pty {
            _master: pair.master,
            writer,
            child,
            incoming,
            parser: vt100::Parser::new_with_callbacks(rows, cols, 0, ClipboardCallbacks::default()),
            frame_text: None,
            frame_scan_tail: Vec::new(),
        })
    }

    pub fn write(&mut self, data: &str) -> io::Result<()> {
        self.writer.write_all(data.as_bytes())?;
        self.writer.flush()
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
        loop {
            output.extend(self.pump_pending());
            if predicate(&self.screen_text()) {
                return Ok(String::from_utf8_lossy(&output).into_owned());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            match self
                .incoming
                .recv_timeout(remaining.min(Duration::from_millis(50)))
            {
                Ok(bytes) => {
                    output.extend_from_slice(&bytes);
                    self.process_terminal_bytes(&bytes);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if predicate(&self.screen_text()) {
                        return Ok(String::from_utf8_lossy(&output).into_owned());
                    }
                    break;
                }
            }
        }
        Err(self.wait_timeout(description))
    }

    pub fn wait_for_condition(
        &mut self,
        predicate: impl Fn(&Pty) -> bool,
        description: &str,
        timeout: Duration,
    ) -> io::Result<()> {
        let deadline = Instant::now() + timeout;
        loop {
            let _ = self.pump_pending();
            if predicate(self) {
                return Ok(());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            match self
                .incoming
                .recv_timeout(remaining.min(Duration::from_millis(50)))
            {
                Ok(bytes) => self.process_terminal_bytes(&bytes),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        if predicate(self) {
            return Ok(());
        }
        Err(self.wait_timeout(description))
    }

    fn wait_timeout(&self, description: &str) -> io::Error {
        let text = self.screen_text();
        let tail: String = text
            .chars()
            .rev()
            .take(6000)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        io::Error::new(
            io::ErrorKind::TimedOut,
            format!("timed out waiting for {description:?}; visible output tail: {tail:?}"),
        )
    }

    pub fn read_for(&mut self, window: Duration) -> String {
        let deadline = Instant::now() + window;
        let mut output = self.pump_pending();
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            match self.incoming.recv_timeout(remaining) {
                Ok(bytes) => {
                    output.extend_from_slice(&bytes);
                    self.process_terminal_bytes(&bytes);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        String::from_utf8_lossy(&output).to_string()
    }

    fn process_terminal_bytes(&mut self, bytes: &[u8]) {
        let carry_len = self.frame_scan_tail.len();
        let mut scan = Vec::with_capacity(carry_len + bytes.len());
        scan.extend_from_slice(&self.frame_scan_tail);
        scan.extend_from_slice(bytes);
        let mut frame_ends = Vec::new();
        if scan.len() >= 6 {
            for index in 0..=scan.len() - 6 {
                if scan[index..index + 5] == *b"\x1b[?25" && matches!(scan[index + 5], b'h' | b'l')
                {
                    let end = index + 6;
                    if end > carry_len && end - carry_len <= bytes.len() {
                        frame_ends.push(end - carry_len);
                    }
                }
            }
        }
        frame_ends.sort_unstable();
        frame_ends.dedup();
        let mut start = 0usize;
        for end in frame_ends {
            if end > start {
                self.parser.process(&bytes[start..end]);
                start = end;
            }
            if self.parser.screen().alternate_screen() {
                self.frame_text = Some(self.visible_contents());
            }
        }
        if start < bytes.len() {
            self.parser.process(&bytes[start..]);
        }
        if !self.parser.screen().alternate_screen() {
            self.frame_text = None;
        }
        self.frame_scan_tail.clear();
        self.frame_scan_tail
            .extend_from_slice(&scan[scan.len().saturating_sub(5)..]);
    }

    fn visible_contents(&self) -> String {
        let (_, cols) = self.parser.screen().size();
        self.parser
            .screen()
            .rows(0, cols.get())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn pump_pending(&mut self) -> Vec<u8> {
        let mut output = Vec::new();
        while let Ok(bytes) = self.incoming.try_recv() {
            output.extend_from_slice(&bytes);
            self.process_terminal_bytes(&bytes);
        }
        output
    }

    pub fn screen_text(&self) -> String {
        if self.parser.screen().alternate_screen() {
            return self.frame_text.clone().unwrap_or_default();
        }
        self.visible_contents()
    }

    #[allow(dead_code)]
    pub fn take_osc52_payloads(&mut self) -> Vec<String> {
        self.pump_pending();
        std::mem::take(&mut self.parser.callbacks_mut().osc52_payloads)
    }

    #[allow(dead_code)]
    pub fn wait_for_osc52_payloads(&mut self, timeout: Duration) -> Vec<String> {
        let deadline = Instant::now() + timeout;
        loop {
            let payloads = self.take_osc52_payloads();
            if !payloads.is_empty() {
                return payloads;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Vec::new();
            }
            match self
                .incoming
                .recv_timeout(remaining.min(Duration::from_millis(50)))
            {
                Ok(bytes) => self.process_terminal_bytes(&bytes),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Vec::new(),
            }
        }
    }

    #[allow(dead_code)]
    pub fn row_style(&self, row: usize) -> Vec<(Option<CellBg>, bool)> {
        let (_, cols) = self.parser.screen().size();
        (0..cols.get())
            .filter_map(|col| {
                self.parser.screen().cell(row as u16, col).map(|cell| {
                    let bg = match cell.bgcolor() {
                        vt100::Color::Default => None,
                        vt100::Color::Idx(index) => Some(CellBg::Indexed(index)),
                        vt100::Color::Rgb(red, green, blue) => Some(CellBg::Rgb(red, green, blue)),
                    };
                    (bg, cell.underline())
                })
            })
            .collect()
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

#[derive(Default)]
pub struct ClipboardCallbacks {
    osc52_payloads: Vec<String>,
}

impl vt100::Callbacks for ClipboardCallbacks {
    fn copy_to_clipboard(&mut self, _: &mut vt100::Screen, _ty: &[u8], data: &[u8]) {
        self.osc52_payloads
            .push(String::from_utf8_lossy(data).into_owned());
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CellBg {
    Indexed(u8),
    Rgb(u8, u8, u8),
}
