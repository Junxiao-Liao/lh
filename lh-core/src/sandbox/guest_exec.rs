//! The bundled command executor: egress review before dispatch, then the
//! command runs in the session guest. Output, timeout, interrupt and spooling
//! stay on the host; a timeout or interrupt kills the guest process group and
//! the VM survives. A VM death leaves the result unknown and invalidates the
//! handle so the next call starts fresh. Spawn returns immediately with a
//! live handle, so background tasks run in the same guest as foreground calls.

use std::{
    sync::{Arc, Mutex, atomic::Ordering},
    time::{Duration, Instant},
};

use microsandbox::ExecEvent;
use tokio::sync::oneshot;

use crate::tools::{
    Action, AllowBasis, BashExecutor, BashRequest, CommandStart, Decision, EgressAction,
    ExecutionLocation, GrantScope, OutputCapture, OwnedBashRequest, RawExit, RawRun, TaskControl,
    results::OutputTail,
};

use super::{
    egress_hosts,
    exec_mapping::{self, KillReason},
    session_sandbox::SessionSandbox,
};

const POLL: Duration = Duration::from_millis(25);

pub struct GuestBashExecutor {
    sandbox: Arc<SessionSandbox>,
}

impl GuestBashExecutor {
    pub fn new(sandbox: Arc<SessionSandbox>) -> Self {
        Self { sandbox }
    }
}

#[async_trait::async_trait]
impl BashExecutor for GuestBashExecutor {
    fn location(&self) -> ExecutionLocation {
        ExecutionLocation::Sandbox
    }

    /// Authorize each extracted destination not already in the allowlist. A
    /// denial is returned as the reason; once/reviewer-allowed hosts widen the
    /// current VM's allowlist, stored grants are picked up at the next ensure.
    async fn review(&self, request: &BashRequest<'_>) -> Option<String> {
        let range = self.sandbox.access_range().await;
        if range.open_network {
            return None;
        }
        let hosts = egress_hosts::extract_hosts(&request.command);
        if hosts.is_empty() {
            return None;
        }
        let allowed = range.egress;
        let mut once_hosts = Vec::new();
        for host in hosts {
            if allowed.contains(&host) {
                continue;
            }
            let action = Action::Egress(EgressAction {
                host: host.clone(),
                location: ExecutionLocation::Sandbox,
            });
            match request
                .approval
                .authorize(&action, request.call_entry, request.now)
                .await
            {
                Decision::Denied { reason } => return Some(reason),
                Decision::Allowed { basis } => {
                    let once = matches!(basis, AllowBasis::ReviewerAllow)
                        || basis.grant_scope() == Some(GrantScope::Once);
                    if once {
                        once_hosts.push(host);
                    }
                }
            }
        }
        if !once_hosts.is_empty() {
            self.sandbox.grant_once_hosts(&once_hosts).await;
        }
        None
    }

    async fn spawn(&self, mut request: OwnedBashRequest) -> CommandStart {
        if request.interrupt.load(Ordering::Relaxed) {
            return CommandStart::Failed(RawRun {
                tail: OutputTail::new(request.limits),
                exit: RawExit::Interrupted { started: false },
                spool: None,
                spool_failed: false,
            });
        }
        let guest = match self.sandbox.guest().await {
            Ok(guest) => guest,
            Err(error) => {
                return CommandStart::Failed(RawRun {
                    tail: OutputTail::new(request.limits),
                    exit: RawExit::SpawnFailed {
                        source: std::io::Error::other(error.to_string()),
                    },
                    spool: None,
                    spool_failed: false,
                });
            }
        };
        let limits = request.limits;
        let command = request.command.clone();
        let workspace = request.working_directory.display().to_string();
        let user = self.sandbox.host_user().to_owned();
        let handle = guest
            .exec_stream_with("bash", move |exec| {
                exec.args(["-c", command.as_str()])
                    .cwd(workspace)
                    .user(user)
                    .stdin_null()
            })
            .await;
        let mut handle = match handle {
            Ok(handle) => handle,
            Err(error) => {
                self.sandbox.invalidate().await;
                return CommandStart::Failed(RawRun {
                    tail: OutputTail::new(limits),
                    exit: RawExit::SpawnFailed {
                        source: std::io::Error::other(error.to_string()),
                    },
                    spool: None,
                    spool_failed: false,
                });
            }
        };
        let control = handle.control();
        let capture = Arc::new(Mutex::new(match request.spool.take() {
            Some(spool) => OutputCapture::with_spool(limits, spool),
            None => OutputCapture::new(limits),
        }));
        let task_control = TaskControl::new(Arc::clone(&capture), request.spool_path.clone());
        let terminate = task_control.terminate_flag();
        let sandbox = Arc::clone(&self.sandbox);
        let (tx, rx) = oneshot::channel();
        tokio::spawn(async move {
            let run = wait_guest(
                &mut handle,
                control,
                capture,
                &request,
                terminate,
                sandbox,
            )
            .await;
            let _ = tx.send(run);
        });
        CommandStart::Running {
            control: task_control,
            completion: rx,
        }
    }
}

async fn wait_guest(
    handle: &mut microsandbox::ExecHandle,
    control: microsandbox::ExecControl,
    capture: Arc<Mutex<OutputCapture>>,
    request: &OwnedBashRequest,
    terminate: Arc<std::sync::atomic::AtomicBool>,
    sandbox: Arc<SessionSandbox>,
) -> RawRun {
    let mut exit_code: Option<i32> = None;
    let mut killed: Option<KillReason> = None;
    let mut started = false;
    let mut vm_died = false;
    let deadline = request.timeout.map(|timeout| Instant::now() + timeout);

    loop {
        if killed.is_none() {
            if request.interrupt.load(Ordering::Relaxed) || terminate.load(Ordering::Relaxed) {
                let _ = control.kill().await;
                killed = Some(KillReason::Interrupt);
            } else if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                let _ = control.kill().await;
                killed = Some(KillReason::Timeout {
                    seconds: request.timeout.map(|timeout| timeout.as_secs()).unwrap_or(0),
                });
            }
        }
        match tokio::time::timeout(POLL, handle.recv()).await {
            Ok(Some(ExecEvent::Started { .. })) => started = true,
            Ok(Some(ExecEvent::Stdout(bytes))) | Ok(Some(ExecEvent::Stderr(bytes))) => {
                let window = {
                    let mut capture = capture
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    capture.append(&bytes, &request.spool_path);
                    capture.progress_window()
                };
                if let Some(window) = window {
                    (request.progress)(&window);
                }
            }
            Ok(Some(ExecEvent::Exited { code })) => {
                exit_code = Some(code);
                break;
            }
            Ok(Some(ExecEvent::Failed(failure))) => {
                let (tail, spool, spool_failed) = finish_capture(&capture, request.limits);
                return RawRun {
                    tail,
                    exit: RawExit::SpawnFailed {
                        source: std::io::Error::other(format!("{failure:?}")),
                    },
                    spool,
                    spool_failed,
                };
            }
            Ok(Some(ExecEvent::StdinError(_))) => {}
            Ok(None) => {
                vm_died = true;
                break;
            }
            Err(_) => {}
        }
    }
    if vm_died {
        sandbox.invalidate().await;
    }
    let (tail, spool, spool_failed) = finish_capture(&capture, request.limits);
    RawRun {
        tail,
        exit: exec_mapping::outcome(exit_code, killed, vm_died, started),
        spool,
        spool_failed,
    }
}

fn finish_capture(
    capture: &Mutex<OutputCapture>,
    limits: crate::tools::results::OutputLimits,
) -> (OutputTail, Option<crate::tools::results::OutputSpool>, bool) {
    capture
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .finish(limits)
}