use std::{
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use super::record_queue::{QueuedRecord, SlowOperation, send_record};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Operation {
    ProgramStart,
    Turn,
    ModelRequest,
    ToolCall,
    ContextAssembly,
    Compaction,
    SessionWrite,
    DrawScreen,
}

impl Operation {
    const ALL: [Self; 8] = [
        Self::ProgramStart,
        Self::Turn,
        Self::ModelRequest,
        Self::ToolCall,
        Self::ContextAssembly,
        Self::Compaction,
        Self::SessionWrite,
        Self::DrawScreen,
    ];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::ProgramStart => "program_start",
            Self::Turn => "turn",
            Self::ModelRequest => "model_request",
            Self::ToolCall => "tool_call",
            Self::ContextAssembly => "context_assembly",
            Self::Compaction => "compaction",
            Self::SessionWrite => "session_write",
            Self::DrawScreen => "draw_screen",
        }
    }

    fn slow_from(self) -> Duration {
        match self {
            Self::ProgramStart => Duration::from_secs(3),
            Self::Turn => Duration::from_secs(3600),
            Self::ModelRequest | Self::Compaction => Duration::from_secs(300),
            Self::ToolCall => Duration::from_secs(600),
            Self::ContextAssembly | Self::SessionWrite => Duration::from_millis(500),
            Self::DrawScreen => Duration::from_millis(100),
        }
    }
}

struct OperationCounter {
    times: AtomicU64,
    failures: AtomicU64,
    total_us: AtomicU64,
    longest_us: AtomicU64,
}

impl OperationCounter {
    const fn new() -> Self {
        Self {
            times: AtomicU64::new(0),
            failures: AtomicU64::new(0),
            total_us: AtomicU64::new(0),
            longest_us: AtomicU64::new(0),
        }
    }

    fn add(&self, duration_us: u64, failed: bool) {
        self.total_us.fetch_add(duration_us, Ordering::Relaxed);
        self.longest_us.fetch_max(duration_us, Ordering::Relaxed);
        if failed {
            self.failures.fetch_add(1, Ordering::Relaxed);
        }
        self.times.fetch_add(1, Ordering::Relaxed);
    }

    fn take(&self) -> OperationTotals {
        OperationTotals {
            times: self.times.swap(0, Ordering::Relaxed),
            failures: self.failures.swap(0, Ordering::Relaxed),
            total_us: self.total_us.swap(0, Ordering::Relaxed),
            longest_us: self.longest_us.swap(0, Ordering::Relaxed),
        }
    }
}

static COUNTERS: [OperationCounter; Operation::ALL.len()] =
    [const { OperationCounter::new() }; Operation::ALL.len()];
static PROGRAM_START: OnceLock<Instant> = OnceLock::new();
static PROGRAM_IS_READY: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct OperationTotals {
    pub times: u64,
    pub failures: u64,
    pub total_us: u64,
    pub longest_us: u64,
}

impl OperationTotals {
    pub(crate) fn plus(self, other: Self) -> Self {
        Self {
            times: self.times.saturating_add(other.times),
            failures: self.failures.saturating_add(other.failures),
            total_us: self.total_us.saturating_add(other.total_us),
            longest_us: self.longest_us.max(other.longest_us),
        }
    }
}

pub(crate) fn take_totals() -> impl Iterator<Item = (Operation, OperationTotals)> {
    Operation::ALL
        .into_iter()
        .zip(&COUNTERS)
        .map(|(operation, counter)| (operation, counter.take()))
        .filter(|(_, totals)| *totals != OperationTotals::default())
}

pub(crate) fn mark_program_start(started: Instant) {
    PROGRAM_START.get_or_init(|| started);
}

pub fn record_program_ready() {
    if let Some(started) = PROGRAM_START.get()
        && !PROGRAM_IS_READY.swap(true, Ordering::Relaxed)
    {
        record_operation(Operation::ProgramStart, started.elapsed(), false);
    }
}

pub fn record_operation(operation: Operation, duration: Duration, failed: bool) {
    record_named_operation(operation, None, None, duration, failed);
}

pub(crate) fn record_named_operation(
    operation: Operation,
    subject: Option<&str>,
    session_id: Option<&str>,
    duration: Duration,
    failed: bool,
) {
    if let Some(counter) = COUNTERS.get(operation as usize) {
        counter.add(
            u64::try_from(duration.as_micros()).unwrap_or(u64::MAX),
            failed,
        );
    }
    if duration >= operation.slow_from() {
        let ended_at_ms = chrono::Utc::now().timestamp_millis();
        let duration_ms = i64::try_from(duration.as_millis()).unwrap_or(i64::MAX);
        send_record(QueuedRecord::SlowOperation(SlowOperation {
            operation,
            subject: subject.map(str::to_owned),
            session_id: session_id.map(str::to_owned),
            started_at_ms: ended_at_ms.saturating_sub(duration_ms),
            duration,
            failed,
        }));
    }
}
