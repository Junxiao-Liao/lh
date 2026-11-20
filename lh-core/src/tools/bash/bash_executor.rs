//! The command-execution seam. The bash tool hands its approved command to a
//! `BashExecutor`; the host implementation runs it as a local process group,
//! and the bundled sandbox implements the same trait over the session guest.
//! The request carries the approval view so a guest executor can review the
//! command's egress destinations before dispatch.

use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

use crate::{
    entry_tree::EntryOrdinal,
    store::TimestampMs,
    tools::{
        Approver, ExecutionLocation,
        results::OutputLimits,
    },
};

use super::bash_execution::{CommandEnvironment, ProgressFn, RawExit, RawRun, run_command};

pub struct BashRequest<'a> {
    pub command: String,
    pub working_directory: PathBuf,
    pub timeout: Duration,
    pub interrupt: Arc<AtomicBool>,
    pub spool_path: PathBuf,
    pub limits: OutputLimits,
    pub environment: CommandEnvironment,
    pub progress: ProgressFn,
    pub approval: Approver<'a>,
    pub call_entry: EntryOrdinal,
    pub now: TimestampMs,
}

#[async_trait::async_trait]
pub trait BashExecutor: Send + Sync {
    fn location(&self) -> ExecutionLocation;
    async fn run(&self, request: BashRequest<'_>) -> RawRun;
}

/// The slim-release executor: the command runs on the host with the harness's
/// privileges, unchanged by the sandbox's absence.
pub struct HostBashExecutor;

#[async_trait::async_trait]
impl BashExecutor for HostBashExecutor {
    fn location(&self) -> ExecutionLocation {
        ExecutionLocation::Host
    }

    async fn run(&self, request: BashRequest<'_>) -> RawRun {
        let BashRequest {
            command,
            working_directory,
            timeout,
            interrupt,
            spool_path,
            limits,
            environment,
            progress,
            ..
        } = request;
        match tokio::task::spawn_blocking(move || {
            run_command(
                &command,
                &working_directory,
                timeout,
                &interrupt,
                &spool_path,
                limits,
                environment,
                progress,
            )
        })
        .await
        {
            Ok(run) => run,
            Err(_) => RawRun {
                tail: crate::tools::results::OutputTail::new(limits),
                exit: RawExit::Unobserved,
                spool: None,
                spool_failed: false,
            },
        }
    }
}