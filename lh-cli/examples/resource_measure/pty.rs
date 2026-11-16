//! A pseudo-terminal hosting the lh binary so it sees a real terminal.

use std::{
    io,
    os::unix::io::FromRawFd,
    os::unix::process::CommandExt,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

pub struct Pty {
    master: i32,
    child: Child,
}

impl Pty {
    pub fn spawn(program: &str, envs: &[(&str, &str)], cwd: &Path) -> io::Result<Pty> {
        let mut master: i32 = 0;
        let mut slave: i32 = 0;
        let winsize = libc::winsize { ws_row: 24, ws_col: 80, ws_xpixel: 0, ws_ypixel: 0 };
        let result = unsafe {
            libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut(), &winsize)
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
        command.current_dir(cwd).stdin(stdin).stdout(stdout).stderr(stderr);
        for (key, value) in envs {
            command.env(key, value);
        }
        let child = unsafe {
            command.pre_exec(move || {
                libc::setsid();
                libc::ioctl(tty, libc::TIOCSCTTY as _, 0);
                Ok(())
            }).spawn()?
        };
        unsafe { libc::close(slave); }
        Ok(Pty { master, child })
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn write(&mut self, data: &str) {
        let bytes = data.as_bytes();
        unsafe { libc::write(self.master, bytes.as_ptr() as *const _, bytes.len()); }
    }

    fn read_available(&mut self) -> Vec<u8> {
        let mut output = Vec::new();
        let mut buffer = [0u8; 8192];
        loop {
            let read = unsafe { libc::read(self.master, buffer.as_mut_ptr() as *mut _, buffer.len()) };
            if read > 0 {
                output.extend_from_slice(&buffer[..read as usize]);
            } else {
                break;
            }
        }
        output
    }

    /// Reads until the visible output contains the marker or the timeout hits.
    /// Returns the elapsed time and whether the marker appeared.
    pub fn read_until(&mut self, marker: &str, timeout: Duration) -> (Duration, bool) {
        let start = Instant::now();
        let (_, found) = self.read_until_text(marker, timeout);
        (start.elapsed(), found)
    }

    /// Like `read_until` but also returns the raw text read during the window.
    pub fn read_until_text(&mut self, marker: &str, timeout: Duration) -> (String, bool) {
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

    pub fn drain(&mut self, window: Duration) {
        let deadline = Instant::now() + window;
        while Instant::now() < deadline {
            self.read_available();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.kill();
        unsafe { libc::close(self.master); }
    }
}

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