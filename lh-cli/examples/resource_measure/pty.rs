use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use nix::{
    fcntl::{FcntlArg, FdFlag, OFlag, fcntl},
    pty::{Winsize, openpty},
};

pub(crate) struct Pty {
    master: File,
    child: Child,
}

impl Pty {
    pub(crate) fn spawn(program: &str, envs: &[(&str, &str)], cwd: &Path) -> io::Result<Pty> {
        let winsize = Winsize {
            ws_row: 24,
            ws_col: 80,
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
        })
    }

    pub(crate) fn pid(&self) -> u32 {
        self.child.id()
    }

    pub(crate) fn write(&mut self, data: &str) {
        let _ = self.master.write_all(data.as_bytes());
    }

    fn read_available(&mut self) -> Vec<u8> {
        let mut output = Vec::new();
        let mut buffer = [0u8; 8192];
        loop {
            match self.master.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    if let Some(slice) = buffer.get(..read) {
                        output.extend_from_slice(slice);
                    }
                }
            }
        }
        output
    }

    pub(crate) fn read_until_text(&mut self, marker: &str, timeout: Duration) -> (String, bool) {
        let start = Instant::now();
        let mut accumulated = Vec::new();
        while start.elapsed() < timeout {
            accumulated.extend(self.read_available());
            let text = String::from_utf8_lossy(&accumulated);
            if strip_ansi(&text).contains(marker) {
                return (text.to_string(), true);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        (String::from_utf8_lossy(&accumulated).to_string(), false)
    }

    pub(crate) fn drain(&mut self, window: Duration) {
        let deadline = Instant::now() + window;
        while Instant::now() < deadline {
            self.read_available();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub(crate) fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.kill();
    }
}

pub(crate) fn strip_ansi(text: &str) -> String {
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
