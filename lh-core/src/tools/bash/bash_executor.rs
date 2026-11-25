//! The command-execution seam. The bash tool hands its approved command to a
//! `BashExecutor`: `review` runs the pre-dispatch access check while the call's
//! approver is alive, and `spawn` starts the command and returns immediately
//! with a live handle, so a foreground call can detach into a background task
//! without restarting the process. The host implementation runs a local
//! process group; the bundled sandbox implements the same trait over the
//! session guest.

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use tokio::sync::oneshot;

use crate::{
    entry_tree::EntryOrdinal,
    store::TimestampMs,
    tools::{Approver, ExecutionLocation, results::{OutputLimits, OutputSpool}},
};

use super::bash_capture::{CaptureSnapshot, OutputCapture};
use super::bash_execution::{
    CommandEnvironment, ProgressFn, RawExit, RawRun, spawn_command,
};

/// The borrowed view a pre-dispatch review needs: the command and the call's
/// approval capability. Nothing here outlives the tool call.
pub struct BashRequest<'a> {
    pub command: String,
    pub working_directory: PathBuf,
    pub approval: Approver<'a>,
    pub call_entry: EntryOrdinal,
    pub now: TimestampMs,
}

/// Everything a spawn needs, owned so a queued start can dispatch later.
pub struct OwnedBashRequest {
    pub command: String,
    pub working_directory: PathBuf,
    /// `None` waits without a deadline: the monitor disposition.
    pub timeout: Option<Duration>,
    pub interrupt: Arc<AtomicBool>,
    pub spool_path: PathBuf,
    pub limits: OutputLimits,
    pub environment: CommandEnvironment,
    pub progress: ProgressFn,
    /// A background task spools from its first byte; foreground spools only
    /// on overflow.
    pub spool: Option<OutputSpool>,
}

/// The live handle of a running command: kill, detach and output snapshots
/// without touching the wait loop.
#[derive(Clone)]
pub struct TaskControl {
    terminate: Arc<AtomicBool>,
    detach: Arc<AtomicBool>,
    capture: Arc<Mutex<OutputCapture>>,
    spool_path: PathBuf,
}

impl TaskControl {
    pub fn new(capture: Arc<Mutex<OutputCapture>>, spool_path: PathBuf) -> Self {
        Self::with_terminate(capture, Arc::new(AtomicBool::new(false)), spool_path)
    }

    pub fn with_terminate(
        capture: Arc<Mutex<OutputCapture>>,
        terminate: Arc<AtomicBool>,
        spool_path: PathBuf,
    ) -> Self {
        Self {
            terminate,
            detach: Arc::new(AtomicBool::new(false)),
            capture,
            spool_path,
        }
    }

    pub fn kill(&self) {
        self.terminate.store(true, Ordering::Relaxed);
    }

    pub fn terminate_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.terminate)
    }

    pub fn request_detach(&self) {
        self.detach.store(true, Ordering::Relaxed);
    }

    pub fn detach_requested(&self) -> bool {
        self.detach.load(Ordering::Relaxed)
    }

    pub fn snapshot(&self) -> CaptureSnapshot {
        self.capture
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .snapshot()
    }

    pub fn ensure_spool(&self) {
        self.capture
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .ensure_spool(&self.spool_path);
    }
}

pub enum CommandStart {
    /// The command never ran: denied, interrupted before spawn, or a spawn
    /// failure. The run is already final.
    Failed(RawRun),
    Running {
        control: TaskControl,
        completion: oneshot::Receiver<RawRun>,
    },
}

#[async_trait::async_trait]
pub trait BashExecutor: Send + Sync {
    fn location(&self) -> ExecutionLocation;

    /// Pre-dispatch access review (the guest's egress check). A returned
    /// reason denies the command; it never runs.
    async fn review(&self, request: &BashRequest<'_>) -> Option<String>;

    /// Start the command and return immediately. The completion receiver
    /// yields the final run once the process ends.
    async fn spawn(&self, request: OwnedBashRequest) -> CommandStart;
}

/// The slim-release executor: the command runs on the host with the harness's
/// privileges, unchanged by the sandbox's absence.
pub struct HostBashExecutor;

#[async_trait::async_trait]
impl BashExecutor for HostBashExecutor {
    fn location(&self) -> ExecutionLocation {
        ExecutionLocation::Host
    }

    async fn review(&self, _request: &BashRequest<'_>) -> Option<String> {
        None
    }

    async fn spawn(&self, request: OwnedBashRequest) -> CommandStart {
        if request.interrupt.load(Ordering::Relaxed) {
            return CommandStart::Failed(RawRun {
                tail: crate::tools::results::OutputTail::new(request.limits),
                exit: RawExit::Interrupted { started: false },
                spool: None,
                spool_failed: false,
            });
        }
        let OwnedBashRequest {
            command,
            working_directory,
            timeout,
            interrupt,
            spool_path,
            limits,
            environment,
            progress,
            spool,
        } = request;
        let host = match spawn_command(
            &command,
            &working_directory,
            environment,
            &spool_path,
            limits,
            spool,
            progress,
        ) {
            Ok(host) => host,
            Err(source) => {
                return CommandStart::Failed(RawRun {
                    tail: crate::tools::results::OutputTail::new(limits),
                    exit: RawExit::SpawnFailed { source },
                    spool: None,
                    spool_failed: false,
                });
            }
        };
        let control = TaskControl::with_terminate(host.capture(), host.terminate_flag(), spool_path);
        let (tx, rx) = oneshot::channel();
        tokio::task::spawn_blocking(move || {
            let run = host.wait(timeout, &interrupt);
            let _ = tx.send(run);
        });
        CommandStart::Running {
            control,
            completion: rx,
        }
    }
}