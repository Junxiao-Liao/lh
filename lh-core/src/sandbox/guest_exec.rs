use std::{
    path::Path,
    sync::{Arc, Mutex, atomic::Ordering},
    time::{Duration, Instant},
};

use microsandbox::ExecEvent;
use rust_i18n::t;
use tokio::sync::oneshot;

use crate::tools::{
    Action, AllowBasis, BashExecutor, BashRequest, CommandStart, Decision, EgressAction,
    ExecutionLocation, GrantScope, OutputCapture, OwnedBashRequest, RawExit, RawRun, TaskControl,
    results::OutputTail,
};

use super::{
    egress_hosts,
    error::SandboxError,
    exec_mapping::{self, KillReason},
    session_sandbox::{Guest, SessionSandbox},
    strings::{NETWORK_CLOSED, NETWORK_LIMITED},
};

const POLL: Duration = Duration::from_millis(25);
const LONGEST_WAIT_AFTER_A_KILL: Duration = Duration::from_secs(5);

pub(crate) struct GuestBashExecutor {
    sandbox: Arc<SessionSandbox>,
}

impl GuestBashExecutor {
    pub(crate) fn new(sandbox: Arc<SessionSandbox>) -> Self {
        Self { sandbox }
    }
}

#[async_trait::async_trait]
impl BashExecutor for GuestBashExecutor {
    fn location(&self) -> ExecutionLocation {
        ExecutionLocation::Sandbox
    }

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
                command: Some(request.command.clone()),
                web_request: None,
                location: ExecutionLocation::Sandbox,
            });
            match request
                .approval
                .authorize(&action, request.call_entry, request.now, &request.cancel)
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
        if request.interrupt.load(Ordering::Relaxed) || request.cancel.is_cancelled() {
            return CommandStart::Failed(RawRun {
                tail: OutputTail::new(request.limits),
                exit: RawExit::Interrupted { started: false },
                spool: None,
                spool_failed: false,
            });
        }
        let progress = Arc::clone(&request.progress);
        let guest = match Box::pin(
            self.sandbox
                .guest(&request.cancel, &move |status| progress(status)),
        )
        .await
        {
            Ok(guest) => guest,
            Err(SandboxError::Interrupted) => {
                return CommandStart::Failed(RawRun {
                    tail: OutputTail::new(request.limits),
                    exit: RawExit::Interrupted { started: false },
                    spool: None,
                    spool_failed: false,
                });
            }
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
        let handle = tokio::select! {
            biased;
            _ = request.cancel.cancelled() => {
                return CommandStart::Failed(RawRun {
                    tail: OutputTail::new(limits),
                    exit: RawExit::Interrupted { started: false },
                    spool: None,
                    spool_failed: false,
                });
            }
            handle = guest.sandbox.exec_stream_with("bash", move |exec| {
                exec.args(["-c", command.as_str()])
                    .cwd(workspace)
                    .user(user)
                    .stdin_null()
            }) => handle,
        };
        let mut handle = match handle {
            Ok(handle) => handle,
            Err(error) => {
                Box::pin(self.sandbox.invalidate(&guest)).await;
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
        let capture = Arc::new(Mutex::new(match request.spool.take() {
            Some(spool) => OutputCapture::with_spool(limits, spool),
            None => OutputCapture::new(limits),
        }));
        if let Some(notice) = &guest.notice {
            append_line(&capture, notice, &request.spool_path);
        }
        let task_control = TaskControl::new(Arc::clone(&capture), request.spool_path.clone());
        let terminate = task_control.terminate_flag();
        let sandbox = Arc::clone(&self.sandbox);
        let (tx, rx) = oneshot::channel();
        tokio::spawn(async move {
            let run = Box::pin(wait_guest(
                &mut handle,
                capture,
                &request,
                terminate,
                &sandbox,
                &guest,
            ))
            .await;
            let _ = tx.send(run);
            Box::pin(sandbox.end_command(guest)).await;
        });
        CommandStart::Running {
            control: task_control,
            completion: rx,
        }
    }
}

async fn wait_guest(
    handle: &mut microsandbox::ExecHandle,
    capture: Arc<Mutex<OutputCapture>>,
    request: &OwnedBashRequest,
    terminate: Arc<std::sync::atomic::AtomicBool>,
    sandbox: &SessionSandbox,
    guest: &Guest,
) -> RawRun {
    let control = handle.control();
    let mut exit_code: Option<i32> = None;
    let mut killed: Option<KillReason> = None;
    let mut started = false;
    let mut kill_deadline: Option<Instant> = None;
    let deadline = request.timeout.map(|timeout| Instant::now() + timeout);

    loop {
        if killed.is_none() {
            if request.interrupt.load(Ordering::Relaxed)
                || request.cancel.is_cancelled()
                || terminate.load(Ordering::Relaxed)
            {
                killed = Some(KillReason::Interrupt);
            } else if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                killed = Some(KillReason::Timeout {
                    seconds: request.timeout.map_or(0, |timeout| timeout.as_secs()),
                });
            }
            if killed.is_some() {
                let wait = match control.kill().await {
                    Ok(()) => LONGEST_WAIT_AFTER_A_KILL,
                    Err(_) => Duration::ZERO,
                };
                kill_deadline = Some(Instant::now() + wait);
            }
        }
        if kill_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            break;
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
            Ok(None) => break,
            Err(_) => {}
        }
    }
    if exit_code.is_none() {
        Box::pin(sandbox.invalidate(guest)).await;
    }
    if exit_code.is_some_and(|code| code != 0)
        && killed.is_none()
        && let Some(hosts) = &guest.hosts_of_limited_network
    {
        append_line(&capture, &limited_network(hosts), &request.spool_path);
    }
    let (tail, spool, spool_failed) = finish_capture(&capture, request.limits);
    RawRun {
        tail,
        exit: exec_mapping::outcome(exit_code, killed, started),
        spool,
        spool_failed,
    }
}

fn limited_network(hosts: &[String]) -> String {
    if hosts.is_empty() {
        t!(NETWORK_CLOSED).to_string()
    } else {
        t!(NETWORK_LIMITED, hosts = hosts.join(", ")).to_string()
    }
}

fn append_line(capture: &Mutex<OutputCapture>, line: &str, spool_path: &Path) {
    let mut capture = capture
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let after_a_line = matches!(capture.snapshot().window.last(), None | Some(b'\n'));
    let line_break = if after_a_line { "" } else { "\n" };
    capture.append(format!("{line_break}{line}\n").as_bytes(), spool_path);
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
