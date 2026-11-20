//! The bundled command executor: egress review before dispatch, then the
//! command runs in the session guest. Output, timeout, interrupt and spooling
//! stay on the host; a timeout or interrupt kills the guest process group and
//! the VM survives. A VM death leaves the result unknown and invalidates the
//! handle so the next call starts fresh.

use std::{
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

use microsandbox::{ExecEvent, Sandbox};

use crate::tools::{
    Action, AllowBasis, BashExecutor, BashRequest, Decision, EgressAction, ExecutionLocation,
    GrantScope, RawExit, RawRun,
    results::{OutputSpool, OutputTail},
};

use super::{
    egress_hosts,
    exec_mapping::{self, KillReason},
    session_sandbox::SessionSandbox,
};

const POLL: Duration = Duration::from_millis(25);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(200);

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

    async fn run(&self, request: BashRequest<'_>) -> RawRun {
        if request.interrupt.load(Ordering::Relaxed) {
            return RawRun {
                tail: OutputTail::new(request.limits),
                exit: RawExit::Interrupted { started: false },
                spool: None,
                spool_failed: false,
            };
        }
        if let Some(denial) = self.review_egress(&request).await {
            return RawRun {
                tail: OutputTail::new(request.limits),
                exit: RawExit::Denied { reason: denial },
                spool: None,
                spool_failed: false,
            };
        }
        let guest = match self.sandbox.guest().await {
            Ok(guest) => guest,
            Err(error) => {
                return RawRun {
                    tail: OutputTail::new(request.limits),
                    exit: RawExit::SpawnFailed {
                        source: std::io::Error::other(error.to_string()),
                    },
                    spool: None,
                    spool_failed: false,
                };
            }
        };
        self.execute(guest, request).await
    }
}

impl GuestBashExecutor {
    /// Authorize each extracted destination not already in the allowlist. A
    /// denial is returned as the reason; once/reviewer-allowed hosts widen the
    /// current VM's allowlist, stored grants are picked up at the next ensure.
    async fn review_egress(&self, request: &BashRequest<'_>) -> Option<String> {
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

    async fn execute(&self, guest: Sandbox, request: BashRequest<'_>) -> RawRun {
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
                return RawRun {
                    tail: OutputTail::new(limits),
                    exit: RawExit::SpawnFailed {
                        source: std::io::Error::other(error.to_string()),
                    },
                    spool: None,
                    spool_failed: false,
                };
            }
        };
        let control = handle.control();
        let mut tail = OutputTail::new(limits);
        let mut spool: Option<OutputSpool> = None;
        let mut spool_failed = false;
        let mut exit_code: Option<i32> = None;
        let mut killed: Option<KillReason> = None;
        let mut started = false;
        let mut vm_died = false;
        let mut last_emit = Instant::now();
        let deadline = Instant::now() + request.timeout;

        loop {
            if killed.is_none() {
                if request.interrupt.load(Ordering::Relaxed) {
                    let _ = control.kill().await;
                    killed = Some(KillReason::Interrupt);
                } else if Instant::now() >= deadline {
                    let _ = control.kill().await;
                    killed = Some(KillReason::Timeout {
                        seconds: request.timeout.as_secs(),
                    });
                }
            }
            match tokio::time::timeout(POLL, handle.recv()).await {
                Ok(Some(ExecEvent::Started { .. })) => started = true,
                Ok(Some(ExecEvent::Stdout(bytes))) | Ok(Some(ExecEvent::Stderr(bytes))) => {
                    capture(
                        &bytes,
                        &mut tail,
                        &mut spool,
                        &mut spool_failed,
                        &request.spool_path,
                    );
                    if last_emit.elapsed() >= PROGRESS_INTERVAL {
                        let window = String::from_utf8_lossy(tail.window()).into_owned();
                        (request.progress)(&window);
                        last_emit = Instant::now();
                    }
                }
                Ok(Some(ExecEvent::Exited { code })) => {
                    exit_code = Some(code);
                    break;
                }
                Ok(Some(ExecEvent::Failed(failure))) => {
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
            self.sandbox.invalidate().await;
        }
        RawRun {
            tail,
            exit: exec_mapping::outcome(exit_code, killed, vm_died, started),
            spool,
            spool_failed,
        }
    }
}

fn capture(
    bytes: &[u8],
    tail: &mut OutputTail,
    spool: &mut Option<OutputSpool>,
    spool_failed: &mut bool,
    spool_path: &std::path::Path,
) {
    tail.append(bytes);
    if let Some(active) = spool.as_mut() {
        if active.write(bytes).is_err() {
            *spool = None;
            *spool_failed = true;
        }
    } else if !*spool_failed && tail.needs_spool() {
        match OutputSpool::create(spool_path) {
            Ok(mut fresh) => match fresh.write(tail.window()) {
                Ok(()) => *spool = Some(fresh),
                Err(_) => *spool_failed = true,
            },
            Err(_) => *spool_failed = true,
        }
    }
    tail.trim();
}