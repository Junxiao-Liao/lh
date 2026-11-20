use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use super::super::results::{OutputLimits, OutputSpool, OutputTail};

const POLL_INTERVAL: Duration = Duration::from_millis(25);
const OUTPUT_IDLE_GRACE: Duration = Duration::from_millis(100);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(200);
const READ_CHUNK: usize = 8 * 1024;

#[cfg(unix)]
use std::os::unix::process::CommandExt;

/// The environment a command runs with. Built-in bash inherits the harness's
/// environment; an extension's `exec` primitive gets a minimal one so it does
/// not accidentally expose the harness's secrets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandEnvironment {
    Inherited,
    Minimal,
}

impl CommandEnvironment {
    fn apply(self, builder: &mut Command) {
        if self == Self::Minimal {
            builder.env_clear();
            for key in ["PATH", "HOME", "LANG", "LC_ALL"] {
                if let Ok(value) = std::env::var(key) {
                    builder.env(key, value);
                }
            }
        }
    }
}

#[derive(Debug)]
pub enum RawExit {
    Exited { code: i32 },
    TimedOut { seconds: u64 },
    Interrupted { started: bool },
    Signaled { signal: i32 },
    Unobserved,
    SpawnFailed { source: std::io::Error },
    /// A pre-run access review (e.g. sandbox egress) denied a resource the
    /// command needs; the command never ran. Reported as denied, not failed.
    Denied { reason: String },
}

pub struct RawRun {
    pub tail: OutputTail,
    pub exit: RawExit,
    pub spool: Option<OutputSpool>,
    pub spool_failed: bool,
}

struct Capture {
    tail: OutputTail,
    spool: Option<OutputSpool>,
    spool_failed: bool,
    closed_pipes: u8,
    last_write: Instant,
    last_emit: Instant,
}

/// A live output observer: called with the current tail window at most once per
/// progress interval while the command runs. It must not block.
pub type ProgressFn = Arc<dyn Fn(&str) + Send + Sync>;

#[allow(clippy::too_many_arguments)]
pub fn run_command(
    command: &str,
    working_directory: &Path,
    timeout: Duration,
    interrupt: &AtomicBool,
    spool_path: &Path,
    limits: OutputLimits,
    environment: CommandEnvironment,
    progress: ProgressFn,
) -> RawRun {
    if interrupt.load(Ordering::Relaxed) {
        return RawRun {
            tail: OutputTail::new(limits),
            exit: RawExit::Interrupted { started: false },
            spool: None,
            spool_failed: false,
        };
    }
    let mut child = match spawn(command, working_directory, environment) {
        Ok(child) => child,
        Err(source) => {
            return RawRun {
                tail: OutputTail::new(limits),
                exit: RawExit::SpawnFailed { source },
                spool: None,
                spool_failed: false,
            };
        }
    };
    let capture = Arc::new(Mutex::new(Capture {
        tail: OutputTail::new(limits),
        spool: None,
        spool_failed: false,
        closed_pipes: 0,
        last_write: Instant::now(),
        last_emit: Instant::now(),
    }));
    let pipes = spawn_readers(&mut child, Arc::clone(&capture), spool_path, progress);
    let exit = wait_for_exit(&mut child, timeout, interrupt);
    drain_readers(&capture, pipes);
    let mut capture = capture
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    RawRun {
        tail: std::mem::replace(&mut capture.tail, OutputTail::new(limits)),
        exit,
        spool: capture.spool.take(),
        spool_failed: capture.spool_failed,
    }
}

fn spawn(
    command: &str,
    working_directory: &Path,
    environment: CommandEnvironment,
) -> std::io::Result<Child> {
    let mut builder = Command::new("bash");
    builder
        .arg("-c")
        .arg(command)
        .current_dir(working_directory)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    environment.apply(&mut builder);
    #[cfg(unix)]
    builder.process_group(0);
    builder.spawn()
}

fn spawn_readers(
    child: &mut Child,
    capture: Arc<Mutex<Capture>>,
    spool_path: &Path,
    progress: ProgressFn,
) -> u8 {
    let mut pipes = 0;
    if let Some(stream) = child.stdout.take() {
        pipes += 1;
        spawn_reader(
            stream,
            Arc::clone(&capture),
            spool_path.to_path_buf(),
            Arc::clone(&progress),
        );
    }
    if let Some(stream) = child.stderr.take() {
        pipes += 1;
        spawn_reader(stream, Arc::clone(&capture), spool_path.to_path_buf(), progress);
    }
    pipes
}

fn spawn_reader(
    mut stream: impl Read + Send + 'static,
    capture: Arc<Mutex<Capture>>,
    spool_path: PathBuf,
    progress: ProgressFn,
) {
    thread::spawn(move || {
        let mut buffer = vec![0; READ_CHUNK];
        loop {
            match stream.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    let chunk = buffer[..read].to_vec();
                    let mut capture = match capture.lock() {
                        Ok(capture) => capture,
                        Err(_) => break,
                    };
                    capture.tail.append(&chunk);
                    if let Some(spool) = capture.spool.as_mut() {
                        if spool.write(&chunk).is_err() {
                            capture.spool = None;
                            capture.spool_failed = true;
                        }
                    } else if !capture.spool_failed && capture.tail.needs_spool() {
                        match OutputSpool::create(&spool_path) {
                            Ok(mut spool) => match spool.write(capture.tail.window()) {
                                Ok(()) => capture.spool = Some(spool),
                                Err(_) => capture.spool_failed = true,
                            },
                            Err(_) => capture.spool_failed = true,
                        }
                    }
                    capture.tail.trim();
                    capture.last_write = Instant::now();
                    if capture.last_emit.elapsed() >= PROGRESS_INTERVAL {
                        let window = String::from_utf8_lossy(capture.tail.window()).into_owned();
                        progress(&window);
                        capture.last_emit = Instant::now();
                    }
                }
            }
        }
        if let Ok(mut capture) = capture.lock() {
            capture.closed_pipes += 1;
        }
    });
}

fn wait_for_exit(child: &mut Child, timeout: Duration, interrupt: &AtomicBool) -> RawExit {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return exited(status),
            Ok(None) => {}
            Err(_) => {
                kill_descendants(child);
                let _ = child.wait();
                return RawExit::Unobserved;
            }
        }
        if interrupt.load(Ordering::Relaxed) {
            kill_descendants(child);
            let _ = child.wait();
            return RawExit::Interrupted { started: true };
        }
        if Instant::now() >= deadline {
            kill_descendants(child);
            let _ = child.wait();
            return RawExit::TimedOut {
                seconds: timeout.as_secs(),
            };
        }
        thread::sleep(POLL_INTERVAL);
    }
}

fn exited(status: ExitStatus) -> RawExit {
    match status.code() {
        Some(code) => RawExit::Exited { code },
        None => signaled(&status),
    }
}

#[cfg(unix)]
fn signaled(status: &ExitStatus) -> RawExit {
    use std::os::unix::process::ExitStatusExt;

    match status.signal() {
        Some(signal) => RawExit::Signaled { signal },
        None => RawExit::Unobserved,
    }
}

#[cfg(not(unix))]
fn signaled(_: &ExitStatus) -> RawExit {
    RawExit::Unobserved
}

fn kill_descendants(child: &mut Child) {
    #[cfg(unix)]
    unsafe {
        libc::killpg(child.id() as i32, libc::SIGKILL);
    }
    #[cfg(not(unix))]
    let _ = child.kill();
}

fn drain_readers(capture: &Mutex<Capture>, pipes: u8) {
    if pipes == 0 {
        return;
    }
    loop {
        let (closed, last_write) = match capture.lock() {
            Ok(capture) => (capture.closed_pipes, capture.last_write),
            Err(_) => break,
        };
        if closed >= pipes || last_write.elapsed() >= OUTPUT_IDLE_GRACE {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use std::{
        sync::{Arc, atomic::AtomicBool},
        time::Duration,
    };

    use super::*;

    fn run(command: &str, timeout: Duration, interrupt: &AtomicBool) -> RawRun {
        let limits = OutputLimits {
            max_lines: 2000,
            max_bytes: 50 * 1024,
        };
        run_command(
            command,
            std::env::temp_dir().as_path(),
            timeout,
            interrupt,
            &std::env::temp_dir().join("unused-spool.log"),
            limits,
            CommandEnvironment::Inherited,
            Arc::new(|_| {}),
        )
    }

    #[test]
    fn a_command_exits_with_its_code_and_output() {
        let interrupt = AtomicBool::new(false);
        let run = run("echo hello; exit 3", Duration::from_secs(30), &interrupt);
        assert!(
            matches!(run.exit, RawExit::Exited { code: 3 }),
            "echo must not flush after exit"
        );
        assert_eq!(run.tail.window(), b"hello\n");
        assert_eq!(run.tail.total_bytes(), 6);
    }

    #[test]
    fn stdout_and_stderr_are_captured_together() {
        let interrupt = AtomicBool::new(false);
        let run = run(
            "echo out; echo err 1>&2",
            Duration::from_secs(30),
            &interrupt,
        );
        assert_eq!(run.tail.total_bytes(), 8);
        let text = String::from_utf8_lossy(run.tail.window());
        assert!(text.contains("out\n") && text.contains("err\n"));
    }

    #[test]
    fn stdin_is_closed_so_a_reading_command_exits() {
        let interrupt = AtomicBool::new(false);
        let started = Instant::now();
        let run = run("cat", Duration::from_secs(30), &interrupt);
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(matches!(run.exit, RawExit::Exited { code: 0 }));
        assert_eq!(run.tail.total_bytes(), 0);
    }

    #[test]
    fn a_timeout_kills_the_command_and_its_descendants() {
        let interrupt = AtomicBool::new(false);
        let run = run(
            "sleep 30 & echo $!; sleep 30",
            Duration::from_secs(1),
            &interrupt,
        );
        assert!(matches!(run.exit, RawExit::TimedOut { seconds: 1 }));
        let text = String::from_utf8_lossy(run.tail.window());
        let grandchild = text.trim().parse::<i32>().unwrap();
        assert!(grandchild > 0);
        wait_for_death(grandchild as u32);
    }

    #[test]
    fn an_interrupt_kills_the_command_and_its_descendants() {
        let interrupt = Arc::new(AtomicBool::new(false));
        let watcher = {
            let interrupt = Arc::clone(&interrupt);
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(300));
                interrupt.store(true, Ordering::Relaxed);
            })
        };
        let run = run(
            "sleep 30 & echo $!; sleep 30",
            Duration::from_secs(60),
            &interrupt,
        );
        watcher.join().unwrap();
        assert!(matches!(run.exit, RawExit::Interrupted { started: true }));
        let text = String::from_utf8_lossy(run.tail.window());
        let grandchild = text.trim().parse::<i32>().unwrap();
        wait_for_death(grandchild as u32);
    }

    #[test]
    fn an_interrupt_before_the_spawn_never_starts_the_command() {
        let interrupt = AtomicBool::new(true);
        let run = run("echo never", Duration::from_secs(30), &interrupt);
        assert!(matches!(run.exit, RawExit::Interrupted { started: false }));
        assert_eq!(run.tail.total_bytes(), 0);
    }

    #[test]
    fn a_missing_working_directory_fails_the_spawn() {
        let limits = OutputLimits {
            max_lines: 2000,
            max_bytes: 50 * 1024,
        };
        let interrupt = AtomicBool::new(false);
        let run = run_command(
            "echo hi",
            Path::new("/no/such/directory/exists"),
            Duration::from_secs(30),
            &interrupt,
            &std::env::temp_dir().join("unused-spool.log"),
            limits,
            CommandEnvironment::Inherited,
            Arc::new(|_| {}),
        );
        assert!(matches!(run.exit, RawExit::SpawnFailed { .. }));
    }

    #[test]
    fn progress_reports_the_live_tail() {
        let interrupt = AtomicBool::new(false);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let observer = Arc::clone(&seen);
        let limits = OutputLimits {
            max_lines: 2000,
            max_bytes: 50 * 1024,
        };
        let run = run_command(
            "echo first; sleep 0.4; echo second",
            std::env::temp_dir().as_path(),
            Duration::from_secs(30),
            &interrupt,
            &std::env::temp_dir().join("unused-progress-spool.log"),
            limits,
            CommandEnvironment::Inherited,
            Arc::new(move |tail: &str| {
                if let Ok(mut seen) = observer.lock() {
                    seen.push(tail.to_owned());
                }
            }),
        );
        assert!(matches!(run.exit, RawExit::Exited { code: 0 }));
        let seen = seen.lock().unwrap();
        assert!(
            seen.iter().any(|tail| tail.contains("first")),
            "progress must report the running tail: {seen:?}"
        );
    }

    #[cfg(unix)]
    fn wait_for_death(pid: u32) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            let alive = unsafe { libc::kill(pid as i32, 0) == 0 };
            if !alive {
                return;
            }
            thread::sleep(Duration::from_millis(25));
        }
        panic!("process {pid} still alive");
    }

    #[cfg(not(unix))]
    fn wait_for_death(pid: u32) {
        let _ = pid;
    }
}
