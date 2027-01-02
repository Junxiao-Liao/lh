use std::collections::BTreeMap;

use crate::diagnostics::{
    CpuProfileRecord, ErrorRecord, OperationTotals, QueuedRecord, SlowOperation,
    count_dropped_record, take_dropped_records, take_totals,
};

const HOUR_MS: i64 = 3_600_000;
const MOST_PENDING_ERRORS: usize = 256;
const MOST_PENDING_SLOW_OPERATIONS: usize = 1024;
const MOST_PENDING_TIMINGS: usize = 256;

pub(super) struct PendingError {
    pub(super) record: ErrorRecord,
    pub(super) last_at_ms: i64,
    pub(super) times: i64,
}

#[derive(Default)]
pub(super) struct PendingRecords {
    pub(super) errors: Vec<PendingError>,
    pub(super) slow_operations: Vec<SlowOperation>,
    pub(super) timings: BTreeMap<(i64, &'static str), OperationTotals>,
    pub(super) cpu_profile: Option<CpuProfileRecord>,
    pub(super) dropped: u64,
}

impl PendingRecords {
    pub(super) fn is_empty(&self) -> bool {
        self.errors.is_empty()
            && self.slow_operations.is_empty()
            && self.timings.is_empty()
            && self.cpu_profile.is_none()
            && self.dropped == 0
    }

    pub(super) fn is_urgent(&self) -> bool {
        !self.errors.is_empty() || self.cpu_profile.is_some()
    }

    pub(super) fn forget_abandoned_cpu_profile(&mut self) {
        self.cpu_profile
            .take_if(|profile| profile.saved_as.is_closed());
    }

    pub(super) fn add(&mut self, record: QueuedRecord) {
        match record {
            QueuedRecord::Error(error) => self.add_error(error.scrubbed()),
            QueuedRecord::SlowOperation(operation) => {
                if self.slow_operations.len() < MOST_PENDING_SLOW_OPERATIONS {
                    self.slow_operations.push(operation);
                } else {
                    count_dropped_record();
                }
            }
            QueuedRecord::CpuProfile(profile) => self.cpu_profile = Some(profile),
        }
    }

    fn add_error(&mut self, error: ErrorRecord) {
        let known = self
            .errors
            .iter_mut()
            .find(|pending| pending.record.is_same_problem(&error));
        if let Some(pending) = known {
            pending.last_at_ms = pending.last_at_ms.max(error.occurred_at_ms);
            pending.times += 1;
        } else if self.errors.len() < MOST_PENDING_ERRORS {
            self.errors.push(PendingError {
                last_at_ms: error.occurred_at_ms,
                record: error,
                times: 1,
            });
        } else {
            count_dropped_record();
        }
    }

    pub(super) fn collect_counters(&mut self, now_ms: i64) {
        let hour_start_ms = now_ms - now_ms.rem_euclid(HOUR_MS);
        for (operation, totals) in take_totals() {
            let known = self
                .timings
                .entry((hour_start_ms, operation.as_str()))
                .or_default();
            *known = known.plus(totals);
        }
        while self.timings.len() > MOST_PENDING_TIMINGS {
            self.timings.pop_first();
            count_dropped_record();
        }
        self.dropped = self.dropped.saturating_add(take_dropped_records());
    }
}
