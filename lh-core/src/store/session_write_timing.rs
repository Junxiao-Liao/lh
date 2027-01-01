use std::{path::Path, time::Instant};

use toasty_core::{
    driver::operation::{Operation as DatabaseOperation, Transaction},
    stmt::Statement,
};

use crate::diagnostics::{Operation, record_named_operation};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum WriteStep {
    Begin,
    Commit,
    Rollback,
    SingleWrite,
    Other,
}

impl WriteStep {
    pub(super) fn of(operation: &DatabaseOperation) -> Self {
        match operation {
            DatabaseOperation::Transaction(Transaction::Start { .. }) => Self::Begin,
            DatabaseOperation::Transaction(Transaction::Commit) => Self::Commit,
            DatabaseOperation::Transaction(Transaction::Rollback) => Self::Rollback,
            DatabaseOperation::Insert(_) => Self::SingleWrite,
            DatabaseOperation::QuerySql(query) if !matches!(query.stmt, Statement::Query(_)) => {
                Self::SingleWrite
            }
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum RunningWrite {
    Transaction(Instant),
    Single(Instant),
}

#[derive(Debug)]
pub(super) struct SessionWriteTiming {
    session_id: String,
    running: Option<RunningWrite>,
}

impl SessionWriteTiming {
    pub(super) fn of_session_database(path: &Path) -> Self {
        Self {
            session_id: path
                .file_stem()
                .map_or_default(|stem| stem.to_string_lossy().into_owned()),
            running: None,
        }
    }

    pub(super) fn step_starts(&mut self, step: WriteStep) {
        if self.running.is_none() {
            self.running = match step {
                WriteStep::Begin => Some(RunningWrite::Transaction(Instant::now())),
                WriteStep::SingleWrite => Some(RunningWrite::Single(Instant::now())),
                WriteStep::Commit | WriteStep::Rollback | WriteStep::Other => None,
            };
        }
    }

    pub(super) fn step_ends(&mut self, step: WriteStep, succeeded: bool) {
        let finished = match (self.running, step) {
            (Some(RunningWrite::Transaction(started)), WriteStep::Commit) => Some(started),
            (Some(RunningWrite::Transaction(started)), WriteStep::Begin) if !succeeded => {
                Some(started)
            }
            (Some(RunningWrite::Single(started)), _) => Some(started),
            (Some(RunningWrite::Transaction(_)), WriteStep::Rollback) => {
                self.running = None;
                None
            }
            _ => None,
        };
        if let Some(started) = finished {
            self.running = None;
            record_named_operation(
                Operation::SessionWrite,
                None,
                Some(&self.session_id),
                started.elapsed(),
                !succeeded,
            );
        }
    }
}
