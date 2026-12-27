use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::{
    entry_tree::EntryOrdinal,
    store::TimestampMs,
    tools::{
        Approver, ExecutionLocation,
        results::{OutputLimits, OutputSpool},
    },
};

use super::bash_capture::{CaptureSnapshot, OutputCapture};
use super::bash_execution::{CommandEnvironment, ProgressFn, RawRun};
#[cfg(not(feature = "sandbox"))]
use super::bash_execution::{RawExit, spawn_command};

pub struct BashRequest<'a> {
    pub command: String,
    pub working_directory: PathBuf,
    pub approval: Approver<'a>,
    pub call_entry: EntryOrdinal,
    pub now: TimestampMs,
    pub cancel: CancellationToken,
}

pub struct OwnedBashRequest {
    pub command: String,
    pub working_directory: PathBuf,
    pub timeout: Option<Duration>,
    pub interrupt: Arc<AtomicBool>,
    pub cancel: CancellationToken,
    pub spool_path: PathBuf,
    pub limits: OutputLimits,
    pub environment: CommandEnvironment,
    pub progress: ProgressFn,
    pub spool: Option<OutputSpool>,
}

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
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .snapshot()
    }

    pub fn ensure_spool(&self) {
        self.capture
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .ensure_spool(&self.spool_path);
    }
}

pub enum CommandStart {
    Failed(RawRun),
    Running {
        control: TaskControl,
        completion: oneshot::Receiver<RawRun>,
    },
}

#[async_trait::async_trait]
pub trait BashExecutor: Send + Sync {
    fn location(&self) -> ExecutionLocation;

    async fn review(&self, request: &BashRequest<'_>) -> Option<String>;

    async fn spawn(&self, request: OwnedBashRequest) -> CommandStart;
}

#[cfg(not(feature = "sandbox"))]
pub(crate) struct HostBashExecutor;

#[cfg(not(feature = "sandbox"))]
#[async_trait::async_trait]
impl BashExecutor for HostBashExecutor {
    fn location(&self) -> ExecutionLocation {
        ExecutionLocation::Host
    }

    async fn review(&self, _request: &BashRequest<'_>) -> Option<String> {
        None
    }

    async fn spawn(&self, request: OwnedBashRequest) -> CommandStart {
        if request.interrupt.load(Ordering::Relaxed) || request.cancel.is_cancelled() {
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
            cancel,
            spool_path,
            limits,
            environment,
            progress,
            spool,
        } = request;
        let host = match spawn_command(super::bash_execution::SpawnCommandSpec {
            command: &command,
            working_directory: &working_directory,
            environment,
            spool_path: &spool_path,
            limits,
            spool,
            progress,
        }) {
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
        let control =
            TaskControl::with_terminate(host.capture(), host.terminate_flag(), spool_path);
        let (tx, rx) = oneshot::channel();
        tokio::task::spawn_blocking(move || {
            let run = host.wait_with_cancel(timeout, &interrupt, &cancel);
            let _ = tx.send(run);
        });
        CommandStart::Running {
            control,
            completion: rx,
        }
    }
}
