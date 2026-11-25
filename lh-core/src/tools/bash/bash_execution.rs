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
use super::{
    bash_capture::OutputCapture,
    platform_shell::{
        PlatformShell, is_missing_pwsh_spawn, minimal_environment_keys, pwsh_missing_error_io,
        shell_invocation,
    },
    process_tree::{ProcessTree, configure_command, signaled_exit},
};

const POLL_INTERVAL: Duration = Duration::from_millis(25);
const OUTPUT_IDLE_GRACE: Duration = Duration::from_millis(100);
const READ_CHUNK: usize = 8 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandEnvironment {
    Inherited,
    Minimal,
}

impl CommandEnvironment {
    fn apply(self, builder: &mut Command, shell: PlatformShell) {
        if self == Self::Minimal {
            builder.env_clear();
            for key in minimal_environment_keys(shell) {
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
    Denied { reason: String },
}

pub struct RawRun {
    pub tail: OutputTail,
    pub exit: RawExit,
    pub spool: Option<OutputSpool>,
    pub spool_failed: bool,
}

pub type ProgressFn = Arc<dyn Fn(&str) + Send + Sync>;

pub struct HostCommand {
    child: Child,
    tree: ProcessTree,
    capture: Arc<Mutex<OutputCapture>>,
    terminate: Arc<AtomicBool>,
    limits: OutputLimits,
    pipes: u8,
}

impl HostCommand {
    pub fn capture(&self) -> Arc<Mutex<OutputCapture>> {
        Arc::clone(&self.capture)
    }

    pub fn terminate_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.terminate)
    }

    pub fn wait(mut self, timeout: Option<Duration>, interrupt: &AtomicBool) -> RawRun {
        let exit = wait_for_exit(
            &mut self.child,
            &self.tree,
            timeout,
            interrupt,
            &self.terminate,
        );
        drain_readers(&self.capture, self.pipes);
        let mut capture = lock(&self.capture);
        let (tail, spool, spool_failed) = capture.finish(self.limits);
        RawRun {
            tail,
            exit,
            spool,
            spool_failed,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_command(
    command: &str,
    working_directory: &Path,
    environment: CommandEnvironment,
    spool_path: &Path,
    limits: OutputLimits,
    spool: Option<OutputSpool>,
    progress: ProgressFn,
) -> std::io::Result<HostCommand> {
    let (mut child, tree) = spawn(command, working_directory, environment)?;
    let capture = Arc::new(Mutex::new(match spool {
        Some(spool) => OutputCapture::with_spool(limits, spool),
        None => OutputCapture::new(limits),
    }));
    let pipes = spawn_readers(&mut child, Arc::clone(&capture), spool_path, progress);
    Ok(HostCommand {
        child,
        tree,
        capture,
        terminate: Arc::new(AtomicBool::new(false)),
        limits,
        pipes,
    })
}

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
    match spawn_command(
        command,
        working_directory,
        environment,
        spool_path,
        limits,
        None,
        progress,
    ) {
        Ok(host) => host.wait(Some(timeout), interrupt),
        Err(source) => RawRun {
            tail: OutputTail::new(limits),
            exit: RawExit::SpawnFailed { source },
            spool: None,
            spool_failed: false,
        },
    }
}

fn spawn(
    command: &str,
    working_directory: &Path,
    environment: CommandEnvironment,
) -> std::io::Result<(Child, ProcessTree)> {
    let shell = PlatformShell::current();
    let (program, args) = shell_invocation(shell, command);
    let mut tree = ProcessTree::new()?;
    let mut builder = Command::new(program);
    builder
        .args(args)
        .current_dir(working_directory)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    environment.apply(&mut builder, shell);
    configure_command(&mut builder);
    let mut child = builder.spawn().map_err(|error| {
        if is_missing_pwsh_spawn(shell, &error) {
            pwsh_missing_error_io()
        } else {
            error
        }
    })?;
    if let Err(error) = tree.attach(&child) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    Ok((child, tree))
}

fn spawn_readers(
    child: &mut Child,
    capture: Arc<Mutex<OutputCapture>>,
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
    capture: Arc<Mutex<OutputCapture>>,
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
                    capture.append(&chunk, &spool_path);
                    if let Some(window) = capture.progress_window() {
                        progress(&window);
                    }
                }
            }
        }
        if let Ok(mut capture) = capture.lock() {
            capture.pipe_closed();
        }
    });
}

fn wait_for_exit(
    child: &mut Child,
    tree: &ProcessTree,
    timeout: Option<Duration>,
    interrupt: &AtomicBool,
    terminate: &AtomicBool,
) -> RawExit {
    let deadline = timeout.map(|timeout| Instant::now() + timeout);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return exited(status),
            Ok(None) => {}
            Err(_) => {
                tree.kill(child);
                let _ = child.wait();
                return RawExit::Unobserved;
            }
        }
        if interrupt.load(Ordering::Relaxed) || terminate.load(Ordering::Relaxed) {
            tree.kill(child);
            let _ = child.wait();
            return RawExit::Interrupted { started: true };
        }
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            tree.kill(child);
            let _ = child.wait();
            return RawExit::TimedOut {
                seconds: timeout.map(|timeout| timeout.as_secs()).unwrap_or(0),
            };
        }
        thread::sleep(POLL_INTERVAL);
    }
}

fn exited(status: ExitStatus) -> RawExit {
    match status.code() {
        Some(code) => RawExit::Exited { code },
        None => signaled_exit(&status),
    }
}

fn drain_readers(capture: &Mutex<OutputCapture>, pipes: u8) {
    if pipes == 0 {
        return;
    }
    loop {
        let (closed, last_write) = match capture.lock() {
            Ok(capture) => (capture.closed_pipes(), capture.last_write()),
            Err(_) => break,
        };
        if closed >= pipes || last_write.elapsed() >= OUTPUT_IDLE_GRACE {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn lock(capture: &Mutex<OutputCapture>) -> std::sync::MutexGuard<'_, OutputCapture> {
    capture
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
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

    fn platform_output_exit_command() -> &'static str {
        if cfg!(windows) {
            "[Console]::Write(\"hello`n\"); exit 3"
        } else {
            "echo hello; exit 3"
        }
    }

    fn platform_stdout_stderr_command() -> &'static str {
        if cfg!(windows) {
            "[Console]::Write(\"out`n\"); [Console]::Error.Write(\"err`n\")"
        } else {
            "echo out; echo err 1>&2"
        }
    }

    fn platform_stdin_eof_command() -> &'static str {
        if cfg!(windows) {
            "[Console]::In.ReadToEnd() | Out-Null"
        } else {
            "cat"
        }
    }

    fn platform_grandchild_sleep_command() -> &'static str {
        if cfg!(windows) {
            "$p = Start-Process pwsh -ArgumentList '-NoLogo','-NoProfile','-NonInteractive','-Command','Start-Sleep 30' -PassThru -WindowStyle Hidden; Write-Output $p.Id; Start-Sleep 30"
        } else {
            "sleep 30 & echo $!; sleep 30"
        }
    }

    fn platform_progress_command() -> &'static str {
        if cfg!(windows) {
            "Write-Output first; Start-Sleep -Milliseconds 400; Write-Output second"
        } else {
            "echo first; sleep 0.4; echo second"
        }
    }

    fn platform_early_sleep_command() -> &'static str {
        if cfg!(windows) {
            "[Console]::Write(\"early`n\"); Start-Sleep 30"
        } else {
            "echo early; sleep 30"
        }
    }

    #[test]
    fn a_command_exits_with_its_code_and_output() {
        let interrupt = AtomicBool::new(false);
        let run = run(
            platform_output_exit_command(),
            Duration::from_secs(30),
            &interrupt,
        );
        assert!(matches!(run.exit, RawExit::Exited { code: 3 }));
        assert_eq!(run.tail.window(), b"hello\n");
        assert_eq!(run.tail.total_bytes(), 6);
    }

    #[test]
    fn stdout_and_stderr_are_captured_together() {
        let interrupt = AtomicBool::new(false);
        let run = run(
            platform_stdout_stderr_command(),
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
        let run = run(
            platform_stdin_eof_command(),
            Duration::from_secs(30),
            &interrupt,
        );
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(matches!(run.exit, RawExit::Exited { code: 0 }));
        assert_eq!(run.tail.total_bytes(), 0);
    }

    #[test]
    fn a_timeout_kills_the_command_and_its_descendants() {
        let interrupt = AtomicBool::new(false);
        let run = run(
            platform_grandchild_sleep_command(),
            Duration::from_secs(2),
            &interrupt,
        );
        assert!(matches!(run.exit, RawExit::TimedOut { seconds: 2 }));
        let text = String::from_utf8_lossy(run.tail.window());
        let grandchild = text.trim().parse::<u32>().unwrap();
        assert!(grandchild > 0);
        wait_for_death(grandchild);
    }

    #[test]
    fn an_interrupt_kills_the_command_and_its_descendants() {
        let limits = OutputLimits {
            max_lines: 2000,
            max_bytes: 50 * 1024,
        };
        let host = spawn_command(
            platform_grandchild_sleep_command(),
            std::env::temp_dir().as_path(),
            CommandEnvironment::Inherited,
            &std::env::temp_dir().join("unused-interrupt-spool.log"),
            limits,
            None,
            Arc::new(|_| {}),
        )
        .unwrap();
        let capture = host.capture();
        let interrupt = Arc::new(AtomicBool::new(false));
        let wait_interrupt = Arc::clone(&interrupt);
        let waiter = thread::spawn(move || host.wait(Some(Duration::from_secs(60)), &wait_interrupt));
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut ready = false;
        while Instant::now() < deadline {
            if lock(&capture).snapshot().window.contains(&b'\n') {
                ready = true;
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(ready, "grandchild pid was not printed before timeout");
        interrupt.store(true, Ordering::Relaxed);
        let run = waiter.join().unwrap();
        assert!(matches!(run.exit, RawExit::Interrupted { started: true }));
        let text = String::from_utf8_lossy(run.tail.window());
        let grandchild = text.trim().parse::<u32>().unwrap();
        wait_for_death(grandchild);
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
        let missing = std::env::temp_dir().join("lh-no-such-directory-exists");
        let run = run_command(
            "echo hi",
            &missing,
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
            platform_progress_command(),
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

    #[test]
    fn a_spawned_command_can_be_terminated_while_it_keeps_running() {
        let limits = OutputLimits {
            max_lines: 2000,
            max_bytes: 50 * 1024,
        };
        let interrupt = AtomicBool::new(false);
        let host = spawn_command(
            platform_early_sleep_command(),
            std::env::temp_dir().as_path(),
            CommandEnvironment::Inherited,
            &std::env::temp_dir().join("unused-detach-spool.log"),
            limits,
            None,
            Arc::new(|_| {}),
        )
        .unwrap();
        let terminate = host.terminate_flag();
        let capture = host.capture();
        let waiter = thread::spawn(move || host.wait(None, &interrupt));
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if lock(&capture).snapshot().total_bytes > 0 {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        terminate.store(true, Ordering::Relaxed);
        let run = waiter.join().unwrap();
        assert!(matches!(run.exit, RawExit::Interrupted { started: true }));
        assert_eq!(run.tail.window(), b"early\n");
    }

    fn wait_for_death(pid: u32) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if !super::super::process_tree::is_process_alive(pid) {
                return;
            }
            thread::sleep(Duration::from_millis(25));
        }
        panic!("process {pid} still alive");
    }
}
