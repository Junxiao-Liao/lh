//! Pure session usage aggregation: totals per request kind, the cached share
//! and the session-average output rate. Missing telemetry stays unavailable:
//! rows without reported usage join no token sum and no rate.

use super::usage_store::RequestUsage;
use crate::session_events::RequestKind;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KindTotals {
    pub requests: u64,
    pub reported: u64,
    pub uncached_input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
    pub reasoning: Option<u64>,
    pub generation_ms: u64,
}

impl KindTotals {
    pub fn total_input(&self) -> u64 {
        self.uncached_input + self.cache_read + self.cache_write
    }

    fn record(&mut self, row: &RequestUsage) {
        self.requests += 1;
        if let Some(usage) = row.usage {
            self.reported += 1;
            self.uncached_input += usage.uncached_input;
            self.cache_read += usage.cache_read;
            self.cache_write += usage.cache_write;
            self.output += usage.output;
            self.reasoning = match (self.reasoning, usage.reasoning) {
                (Some(total), Some(value)) => Some(total + value),
                (None, Some(value)) => Some(value),
                (total, None) => total,
            };
            self.generation_ms += row.duration_ms;
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UsageTotals {
    pub turn: KindTotals,
    pub side: KindTotals,
    pub summary: KindTotals,
    pub child: KindTotals,
    pub research: KindTotals,
}

impl UsageTotals {
    pub fn requests(&self) -> u64 {
        self.turn.requests
            + self.side.requests
            + self.summary.requests
            + self.child.requests
            + self.research.requests
    }

    pub fn total_input(&self) -> u64 {
        self.turn.total_input()
            + self.side.total_input()
            + self.summary.total_input()
            + self.child.total_input()
            + self.research.total_input()
    }

    pub fn total_output(&self) -> u64 {
        self.turn.output
            + self.side.output
            + self.summary.output
            + self.child.output
            + self.research.output
    }

    pub fn output_rate(&self) -> Option<f64> {
        let output = self.total_output();
        let ms = self.turn.generation_ms
            + self.side.generation_ms
            + self.summary.generation_ms
            + self.child.generation_ms
            + self.research.generation_ms;
        if ms == 0 {
            None
        } else {
            Some(output as f64 / (ms as f64 / 1000.0))
        }
    }

    pub fn cache_share(&self) -> Option<f64> {
        let input = self.total_input();
        let reported = self.turn.reported
            + self.side.reported
            + self.summary.reported
            + self.child.reported
            + self.research.reported;
        if input == 0 || reported == 0 {
            None
        } else {
            let read = self.turn.cache_read
                + self.side.cache_read
                + self.summary.cache_read
                + self.child.cache_read
                + self.research.cache_read;
            Some(read as f64 / input as f64)
        }
    }
}

pub fn usage_totals(rows: &[RequestUsage]) -> UsageTotals {
    let mut totals = UsageTotals::default();
    for row in rows {
        match row.kind {
            RequestKind::Turn => totals.turn.record(row),
            RequestKind::Side => totals.side.record(row),
            RequestKind::Summary => totals.summary.record(row),
            RequestKind::Child => totals.child.record(row),
            RequestKind::Research => totals.research.record(row),
        }
    }
    totals
}