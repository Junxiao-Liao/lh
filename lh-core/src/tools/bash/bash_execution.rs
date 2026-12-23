use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use process_wrap::std::ChildWrapper;
use tokio_util::sync::CancellationToken;

use super::super::results::{OutputLimits, OutputSpool, OutputTail};
use super::{
    bash_capture::OutputCapture,
    platform_shell::{
        PlatformShell, is_missing_pwsh_spawn, minimal_environment_keys, pwsh_missing_error_io,
        shell_invocation,
    },
    process_tree::{signaled_exit, spawn_in_process_tree},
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

pub(super) type ProgressFn = Arc<dyn Fn(&str) + Send + Sync>;

pub(super) struct HostCommand {
    child: Option<Box<dyn ChildWrapper>>,
    capture: Arc<Mutex<OutputCapture>>,
    terminate: Arc<AtomicBool>,
    limits: OutputLimits,
    pipes: u8,
}

impl Drop for HostCommand {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.start_kill();
            let _ = child.wait();
        }
    }
}

impl HostCommand {
    #[cfg(not(feature = "sandbox"))]
    pub(super) fn capture(&self) -> Arc<Mutex<OutputCapture>> {
        Arc::clone(&self.capture)
    }

    #[cfg(not(feature = "sandbox"))]
    pub(super) fn terminate_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.terminate)
    }

    pub(super) fn wait(self, timeout: Option<Duration>, interrupt: &AtomicBool) -> RawRun {
        let cancel = CancellationToken::new();
        self.wait_with_cancel(timeout, interrupt, &cancel)
    }

    pub(super) fn wait_with_cancel(
        mut self,
        timeout: Option<Duration>,
        interrupt: &AtomicBool,
        cancel: &CancellationToken,
    ) -> RawRun {
        let exit = match self.child.as_mut() {
            Some(child) => {
                wait_for_exit(child.as_mut(), timeout, interrupt, &self.terminate, cancel)
            }
            None => RawExit::Unobserved,
        };
        self.child = None;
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

pub(super) struct SpawnCommandSpec<'a> {
    pub command: &'a str,
    pub working_directory: &'a Path,
    pub environment: CommandEnvironment,
    pub spool_path: &'a Path,
    pub limits: OutputLimits,
    pub spool: Option<OutputSpool>,
    pub progress: ProgressFn,
}

pub(super) fn spawn_command(spec: SpawnCommandSpec<'_>) -> std::io::Result<HostCommand> {
    let SpawnCommandSpec {
        command,
        working_directory,
        environment,
        spool_path,
        limits,
        spool,
        progress,
    } = spec;
    let mut child = spawn(command, working_directory, environment)?;
    let capture = Arc::new(Mutex::new(match spool {
        Some(spool) => OutputCapture::with_spool(limits, spool),
        None => OutputCapture::new(limits),
    }));
    let pipes = spawn_readers(child.as_mut(), Arc::clone(&capture), spool_path, progress);
    Ok(HostCommand {
        child: Some(child),
        capture,
        terminate: Arc::new(AtomicBool::new(false)),
        limits,
        pipes,
    })
}

pub(crate) struct RunCommandSpec<'a> {
    pub command: &'a str,
    pub working_directory: &'a Path,
    pub timeout: Duration,
    pub interrupt: &'a AtomicBool,
    pub spool_path: &'a Path,
    pub limits: OutputLimits,
    pub environment: CommandEnvironment,
    pub progress: ProgressFn,
}

pub(crate) fn run_command(spec: RunCommandSpec<'_>) -> RawRun {
    let RunCommandSpec {
        command,
        working_directory,
        timeout,
        interrupt,
        spool_path,
        limits,
        environment,
        progress,
    } = spec;
    if interrupt.load(Ordering::Relaxed) {
        return RawRun {
            tail: OutputTail::new(limits),
            exit: RawExit::Interrupted { started: false },
            spool: None,
            spool_failed: false,
        };
    }
    match spawn_command(SpawnCommandSpec {
        command,
        working_directory,
        environment,
        spool_path,
        limits,
        spool: None,
        progress,
    }) {
        Ok(host) => host.wait(Some(timeout), interrupt),
        Err(source) => RawRun {
            tail: OutputTail::new(limits),
            exit: RawExit::SpawnFailed { source },
            spool: None,
            spool_failed: false,
        },
    }
}

pub(crate) struct RunProgramSpec<'a> {
    pub program: &'a str,
    pub args: &'a [String],
    pub working_directory: &'a Path,
    pub timeout: Duration,
    pub interrupt: &'a AtomicBool,
    pub spool_path: &'a Path,
    pub limits: OutputLimits,
    pub environment: CommandEnvironment,
    pub progress: ProgressFn,
}

pub(crate) fn run_program(spec: RunProgramSpec<'_>) -> RawRun {
    let RunProgramSpec {
        program,
        args,
        working_directory,
        timeout,
        interrupt,
        spool_path,
        limits,
        environment,
        progress,
    } = spec;
    if interrupt.load(Ordering::Relaxed) {
        return RawRun {
            tail: OutputTail::new(limits),
            exit: RawExit::Interrupted { started: false },
            spool: None,
            spool_failed: false,
        };
    }
    let shell = PlatformShell::current();
    let mut builder = Command::new(program);
    builder
        .args(args)
        .current_dir(working_directory)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    environment.apply(&mut builder, shell);
    let mut child = match spawn_in_process_tree(builder) {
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
    let capture = Arc::new(Mutex::new(OutputCapture::new(limits)));
    let pipes = spawn_readers(child.as_mut(), Arc::clone(&capture), spool_path, progress);
    HostCommand {
        child: Some(child),
        capture,
        terminate: Arc::new(AtomicBool::new(false)),
        limits,
        pipes,
    }
    .wait(Some(timeout), interrupt)
}

fn spawn(
    command: &str,
    working_directory: &Path,
    environment: CommandEnvironment,
) -> std::io::Result<Box<dyn ChildWrapper>> {
    let shell = PlatformShell::current();
    let (program, args) = shell_invocation(shell, command);
    let mut builder = Command::new(program);
    builder
        .args(args)
        .current_dir(working_directory)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    environment.apply(&mut builder, shell);
    spawn_in_process_tree(builder).map_err(|error| {
        if is_missing_pwsh_spawn(shell, &error) {
            pwsh_missing_error_io()
        } else {
            error
        }
    })
}

fn spawn_readers(
    child: &mut dyn ChildWrapper,
    capture: Arc<Mutex<OutputCapture>>,
    spool_path: &Path,
    progress: ProgressFn,
) -> u8 {
    let mut pipes = 0;
    if let Some(stream) = child.stdout().take() {
        pipes += 1;
        spawn_reader(
            stream,
            Arc::clone(&capture),
            spool_path.to_path_buf(),
            Arc::clone(&progress),
        );
    }
    if let Some(stream) = child.stderr().take() {
        pipes += 1;
        spawn_reader(
            stream,
            Arc::clone(&capture),
            spool_path.to_path_buf(),
            progress,
        );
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
    child: &mut dyn ChildWrapper,
    timeout: Option<Duration>,
    interrupt: &AtomicBool,
    terminate: &AtomicBool,
    cancel: &CancellationToken,
) -> RawExit {
    let deadline = timeout.map(|timeout| Instant::now() + timeout);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return exited(status),
            Ok(None) => {}
            Err(_) => {
                let _ = child.start_kill();
                let _ = child.wait();
                return RawExit::Unobserved;
            }
        }
        if interrupt.load(Ordering::Relaxed)
            || terminate.load(Ordering::Relaxed)
            || cancel.is_cancelled()
        {
            let _ = child.start_kill();
            let _ = child.wait();
            return RawExit::Interrupted { started: true };
        }
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            let _ = child.start_kill();
            let _ = child.wait();
            return RawExit::TimedOut {
                seconds: timeout.map_or(0, |timeout| timeout.as_secs()),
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
