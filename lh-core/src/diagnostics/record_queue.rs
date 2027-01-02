use std::{
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use tokio::sync::{mpsc, oneshot};

use super::{error_record::ErrorRecord, operation::Operation};

const QUEUED_RECORDS: usize = 512;

static QUEUE: OnceLock<mpsc::Sender<QueuedRecord>> = OnceLock::new();
static DROPPED_RECORDS: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub(crate) enum QueuedRecord {
    Error(ErrorRecord),
    SlowOperation(SlowOperation),
    CpuProfile(CpuProfileRecord),
}

#[derive(Debug)]
pub(crate) struct CpuProfileRecord {
    pub started_at_ms: i64,
    pub duration: Duration,
    pub samples_per_second: i64,
    pub samples: u64,
    pub stacks: String,
    pub saved_as: oneshot::Sender<i64>,
}

#[derive(Debug)]
pub(crate) struct SlowOperation {
    pub operation: Operation,
    pub subject: Option<String>,
    pub session_id: Option<String>,
    pub started_at_ms: i64,
    pub duration: Duration,
    pub failed: bool,
}

pub(crate) fn open_record_queue() -> Option<mpsc::Receiver<QueuedRecord>> {
    let (sender, receiver) = mpsc::channel(QUEUED_RECORDS);
    QUEUE.set(sender).ok()?;
    Some(receiver)
}

pub(crate) fn send_record(record: QueuedRecord) {
    if let Some(queue) = QUEUE.get()
        && queue.try_send(record).is_err()
    {
        count_dropped_record();
    }
}

pub(crate) fn count_dropped_record() {
    DROPPED_RECORDS.fetch_add(1, Ordering::Relaxed);
}

pub(crate) fn take_dropped_records() -> u64 {
    DROPPED_RECORDS.swap(0, Ordering::Relaxed)
}
