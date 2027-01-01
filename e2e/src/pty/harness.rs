use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    num::NonZeroU16,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};

use crate::failure_details::show;

use super::windows_conpty::{
    CursorQueryScanner, escape_raw_tail, format_cursor_position_reply,
    write_like_a_windows_terminal,
};

const RAW_TAIL_CAPACITY: usize = 2048;
const LAST_OUTPUT_WINDOW: Duration = Duration::from_millis(200);
const PAUSE_THAT_ENDS_A_FRAME: Duration = Duration::from_millis(120);

pub struct SpawnOptions {
    pub cols: u16,
    pub rows: u16,
    pub remove_envs: Vec<String>,
    pub crash_log_path: Option<PathBuf>,
}

impl Default for SpawnOptions {
    fn default() -> Self {
        Self {
            cols: 80,
            rows: 24,
            remove_envs: Vec::new(),
            crash_log_path: None,
        }
    }
}

pub struct Pty {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn portable_pty::Child + Send>,
    incoming: Receiver<Vec<u8>>,
    parser: vt100::Parser<ClipboardCallbacks>,
    frame_text: Option<String>,
    frame_scan_tail: Vec<u8>,
    cursor_scanner: CursorQueryScanner,
    raw_tail: VecDeque<u8>,
    started_at: Instant,
    last_output_at: Instant,
    crash_log_path: Option<PathBuf>,
}

impl Pty {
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
        Self::spawn_with_options(
            program,
            args,
            envs,
            cwd,
            SpawnOptions {
                cols,
                rows,
                ..SpawnOptions::default()
            },
        )
    }

    pub fn spawn_with_options(
        program: &str,
        args: &[&str],
        envs: &[(&str, &str)],
        cwd: &Path,
        options: SpawnOptions,
    ) -> io::Result<Pty> {
        let size = PtySize {
            rows: options.rows,
            cols: options.cols,
            pixel_width: 0,
            pixel_height: 0,
        };
        let pair = native_pty_system()
            .openpty(size)
            .map_err(io::Error::other)?;
        let mut command = CommandBuilder::new(program);
        command.args(args);
        command.cwd(cwd);
        show("start in a terminal", &format!("{program} {args:?}"));
        for key in &options.remove_envs {
            command.env_remove(key);
        }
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
        let rows = NonZeroU16::new(options.rows).unwrap_or(vt100::Parser::DEFAULT_ROWS);
        let cols = NonZeroU16::new(options.cols).unwrap_or(vt100::Parser::DEFAULT_COLS);
        Ok(Pty {
            master: pair.master,
            writer,
            child,
            incoming,
            parser: vt100::Parser::new_with_callbacks(rows, cols, 0, ClipboardCallbacks::default()),
            frame_text: None,
            frame_scan_tail: Vec::new(),
            cursor_scanner: CursorQueryScanner::default(),
            raw_tail: VecDeque::with_capacity(RAW_TAIL_CAPACITY),
            started_at: Instant::now(),
            last_output_at: Instant::now(),
            crash_log_path: options.crash_log_path,
        })
    }

    pub fn process_id(&self) -> Option<u32> {
        self.child.process_id()
    }

    pub fn write(&mut self, data: &str) -> io::Result<()> {
        show("typed", &format!("{data:?}"));
        if cfg!(windows) {
            return write_like_a_windows_terminal(&mut self.writer, data);
        }
        self.writer.write_all(data.as_bytes())?;
        self.writer.flush()
    }

    pub fn resize(&mut self, cols: u16, rows: u16) -> io::Result<()> {
        show("resize the terminal", &format!("{cols}x{rows}"));
        self.parser.set_size(
            NonZeroU16::new(rows).unwrap_or(vt100::Parser::DEFAULT_ROWS),
            NonZeroU16::new(cols).unwrap_or(vt100::Parser::DEFAULT_COLS),
        );
        self.master
            .resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(io::Error::other)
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
        show("wait for screen", description);
        let deadline = Instant::now() + timeout;
        let mut output = Vec::new();
        loop {
            output.extend(self.pump_pending());
            if predicate(&self.screen_text()) {
                self.finish_frame_on_windows(&predicate);
                show("screen", &self.screen_text());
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
                Err(mpsc::RecvTimeoutError::Timeout) => self.accept_quiet_screen_as_frame(),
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
                Err(mpsc::RecvTimeoutError::Timeout) => self.accept_quiet_screen_as_frame(),
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        if predicate(self) {
            return Ok(());
        }
        Err(self.wait_timeout(description))
    }

    pub fn wait_for_exit(&mut self, timeout: Duration) -> io::Result<portable_pty::ExitStatus> {
        let deadline = Instant::now() + timeout;
        loop {
            let _ = self.pump_pending();
            if let Some(status) = self.child.try_wait()? {
                self.read_for(LAST_OUTPUT_WINDOW);
                return Ok(status);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(self.wait_timeout("child exit"));
            }
            match self
                .incoming
                .recv_timeout(remaining.min(Duration::from_millis(50)))
            {
                Ok(bytes) => self.process_terminal_bytes(&bytes),
                Err(mpsc::RecvTimeoutError::Timeout) => self.accept_quiet_screen_as_frame(),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    thread::sleep(remaining.min(Duration::from_millis(10)));
                }
            }
        }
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
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    self.accept_quiet_screen_as_frame();
                    break;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        String::from_utf8_lossy(&output).to_string()
    }

    pub fn raw_tail_bytes(&self) -> Vec<u8> {
        self.raw_tail.iter().copied().collect()
    }

    pub fn screen_text(&self) -> String {
        if self.parser.screen().alternate_screen() {
            return self.frame_text.clone().unwrap_or_default();
        }
        self.visible_contents()
    }

    pub fn take_osc52_payloads(&mut self) -> Vec<String> {
        self.pump_pending();
        std::mem::take(&mut self.parser.callbacks_mut().osc52_payloads)
    }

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
                Err(mpsc::RecvTimeoutError::Timeout) => self.accept_quiet_screen_as_frame(),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Vec::new(),
            }
        }
    }

    pub fn underlined_columns(&self, row: usize) -> Vec<usize> {
        self.screen_rows()
            .nth(row)
            .into_iter()
            .flatten()
            .enumerate()
            .filter_map(|(col, cell)| cell.underline().then_some(col))
            .collect()
    }

    pub fn reversed_text(&self) -> Vec<String> {
        self.screen_rows()
            .map(|row| {
                row.into_iter()
                    .filter(|cell| cell.inverse())
                    .map(vt100::Cell::contents)
                    .collect::<String>()
            })
            .filter(|text| !text.trim().is_empty())
            .collect()
    }

    pub fn shows_colors(&self) -> bool {
        self.screen_rows().flatten().any(|cell| {
            cell.fgcolor() != vt100::Color::Default || cell.bgcolor() != vt100::Color::Default
        })
    }

    pub fn cursor_position(&self) -> (u16, u16) {
        self.parser.screen().cursor_position()
    }

    fn screen_rows(&self) -> impl Iterator<Item = Vec<&vt100::Cell>> {
        let screen = self.parser.screen();
        let (rows, cols) = screen.size();
        (0..rows.get()).map(move |row| {
            (0..cols.get())
                .filter_map(|col| screen.cell(row, col))
                .collect()
        })
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn finish_frame_on_windows(&mut self, predicate: &impl Fn(&str) -> bool) {
        if !cfg!(windows) || !self.parser.screen().alternate_screen() {
            return;
        }
        let matching = self.screen_text();
        self.read_for(PAUSE_THAT_ENDS_A_FRAME);
        let finished = self.visible_contents();
        self.frame_text = Some(if predicate(&finished) {
            finished
        } else {
            matching
        });
    }

    fn accept_quiet_screen_as_frame(&mut self) {
        if cfg!(windows)
            && self.parser.screen().alternate_screen()
            && self.last_output_at.elapsed() >= PAUSE_THAT_ENDS_A_FRAME
        {
            self.frame_text = Some(self.visible_contents());
        }
    }

    fn process_terminal_bytes(&mut self, bytes: &[u8]) {
        self.last_output_at = Instant::now();
        self.record_raw_tail(bytes);
        let cpr_queries = self.cursor_scanner.count_queries(bytes);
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
        if cpr_queries > 0 {
            let (row, col) = self.parser.screen().cursor_position();
            let reply = format_cursor_position_reply(row, col);
            for _ in 0..cpr_queries {
                let _ = self.writer.write_all(reply.as_bytes());
            }
            let _ = self.writer.flush();
        }
    }

    fn record_raw_tail(&mut self, bytes: &[u8]) {
        if bytes.len() >= RAW_TAIL_CAPACITY {
            self.raw_tail.clear();
            let start = bytes.len() - RAW_TAIL_CAPACITY;
            self.raw_tail.extend(&bytes[start..]);
            return;
        }
        let overflow = self
            .raw_tail
            .len()
            .saturating_add(bytes.len())
            .saturating_sub(RAW_TAIL_CAPACITY);
        if overflow > 0 {
            let drain = overflow.min(self.raw_tail.len());
            self.raw_tail.drain(0..drain);
        }
        self.raw_tail.extend(bytes);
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

    fn wait_timeout(&mut self, description: &str) -> io::Error {
        io::Error::new(
            io::ErrorKind::TimedOut,
            format!("timed out waiting for {description:?}\n{}", self.report()),
        )
    }

    fn report(&mut self) -> String {
        let (rows, cols) = self.parser.screen().size();
        let (cursor_row, cursor_col) = self.parser.screen().cursor_position();
        let elapsed = self.started_at.elapsed();
        let exit_status = self.child.try_wait().ok().flatten();
        let numbered_screen = self
            .screen_text()
            .lines()
            .enumerate()
            .map(|(index, line)| format!("{:02}| {line}", index + 1))
            .collect::<Vec<_>>()
            .join("\n");
        let raw_escaped = escape_raw_tail(&self.raw_tail_bytes());
        let crash_tail = self
            .crash_log_path
            .as_deref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .map_or_default(|content| {
                let tail: String = content
                    .chars()
                    .rev()
                    .take(2048)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect();
                format!("\ncrash_log_tail:\n{tail}")
            });
        format!(
            "size: {rows}x{cols}, cursor: ({cursor_row}, {cursor_col}), elapsed: {elapsed:?}, exit: {exit_status:?}\nscreen:\n{numbered_screen}\nraw_tail_2k:\n{raw_escaped}{crash_tail}"
        )
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.pump_pending();
        let report = self.report();
        show("terminal at the end", &report);
        self.kill();
    }
}

#[derive(Default)]
struct ClipboardCallbacks {
    osc52_payloads: Vec<String>,
}

impl vt100::Callbacks for ClipboardCallbacks {
    fn copy_to_clipboard(&mut self, _: &mut vt100::Screen, _ty: &[u8], data: &[u8]) {
        self.osc52_payloads
            .push(String::from_utf8_lossy(data).into_owned());
    }
}
