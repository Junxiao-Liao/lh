#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    io,
    os::unix::io::FromRawFd,
    os::unix::process::CommandExt,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

/// A pseudo-terminal hosting a child process, so the TUI sees a real terminal
/// on stdin and stdout. Unix-only measurement machinery.
pub struct Pty {
    master: i32,
    child: Child,
}

impl Pty {
    pub fn spawn(program: &str, args: &[&str], envs: &[(&str, &str)], cwd: &Path) -> io::Result<Pty> {
        let mut master: i32 = 0;
        let mut slave: i32 = 0;
        let winsize = libc::winsize {
            ws_row: 24,
            ws_col: 80,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let result = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &winsize,
            )
        };
        if result != 0 {
            return Err(io::Error::last_os_error());
        }
        unsafe {
            let flags = libc::fcntl(master, libc::F_GETFL);
            libc::fcntl(master, libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
        let stdin = unsafe { Stdio::from_raw_fd(libc::dup(slave)) };
        let stdout = unsafe { Stdio::from_raw_fd(libc::dup(slave)) };
        let stderr = unsafe { Stdio::from_raw_fd(libc::dup(slave)) };
        let tty = slave;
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
        let child = unsafe {
            command
                .pre_exec(move || {
                    libc::setsid();
                    libc::ioctl(tty, libc::TIOCSCTTY as _, 0);
                    Ok(())
                })
                .spawn()?
        };
        unsafe {
            libc::close(slave);
        }
        Ok(Pty { master, child })
    }

    pub fn write(&mut self, data: &str) -> io::Result<()> {
        let bytes = data.as_bytes();
        let written = unsafe { libc::write(self.master, bytes.as_ptr() as *const _, bytes.len()) };
        if written < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Reads whatever output is available within the window.
    pub fn read_for(&mut self, window: Duration) -> String {
        let deadline = Instant::now() + window;
        let mut output = Vec::new();
        let mut buffer = [0u8; 4096];
        while Instant::now() < deadline {
            let read = unsafe {
                libc::read(self.master, buffer.as_mut_ptr() as *mut _, buffer.len())
            };
            if read > 0 {
                output.extend_from_slice(&buffer[..read as usize]);
            } else {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        String::from_utf8_lossy(&output).to_string()
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.kill();
        unsafe {
            libc::close(self.master);
        }
    }
}

/// Strips ANSI escape sequences so assertions can match visible text.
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