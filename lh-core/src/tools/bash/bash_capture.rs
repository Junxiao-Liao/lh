use std::{
    path::Path,
    time::{Duration, Instant},
};

use super::super::results::{OutputLimits, OutputSpool, OutputTail};

const PROGRESS_INTERVAL: Duration = Duration::from_millis(200);

pub struct OutputCapture {
    tail: OutputTail,
    spool: Option<OutputSpool>,
    spool_failed: bool,
    closed_pipes: u8,
    finished: bool,
    last_write: Instant,
    last_emit: Instant,
}

#[derive(Clone, Debug)]
pub struct CaptureSnapshot {
    pub window: Vec<u8>,
    pub window_starts_mid_line: bool,
    pub total_bytes: u64,
    pub total_lines: u64,
    pub last_write: Instant,
    pub spool_failed: bool,
    pub unsaved_bytes: u64,
}

impl OutputCapture {
    pub fn new(limits: OutputLimits) -> Self {
        Self {
            tail: OutputTail::new(limits),
            spool: None,
            spool_failed: false,
            closed_pipes: 0,
            finished: false,
            last_write: Instant::now(),
            last_emit: Instant::now(),
        }
    }

    pub fn with_spool(limits: OutputLimits, spool: OutputSpool) -> Self {
        Self {
            spool: Some(spool),
            ..Self::new(limits)
        }
    }

    pub fn append(&mut self, chunk: &[u8], spool_path: &Path) {
        if self.finished {
            return;
        }
        self.tail.append(chunk);
        if let Some(spool) = self.spool.as_mut() {
            if spool.write(chunk).is_err() {
                self.spool = None;
                self.spool_failed = true;
            }
        } else if !self.spool_failed && self.tail.needs_spool() {
            self.open_spool(spool_path);
        }
        self.tail.trim();
        self.last_write = Instant::now();
    }

    pub fn ensure_spool(&mut self, spool_path: &Path) {
        if self.spool.is_none() && !self.spool_failed {
            self.open_spool(spool_path);
        }
    }

    fn open_spool(&mut self, spool_path: &Path) {
        match OutputSpool::create(spool_path) {
            Ok(mut spool) => match spool.write(self.tail.window()) {
                Ok(()) => self.spool = Some(spool),
                Err(_) => self.spool_failed = true,
            },
            Err(_) => self.spool_failed = true,
        }
    }

    pub fn progress_window(&mut self) -> Option<String> {
        if self.finished || self.last_emit.elapsed() < PROGRESS_INTERVAL {
            return None;
        }
        self.last_emit = Instant::now();
        Some(String::from_utf8_lossy(self.tail.window()).into_owned())
    }

    pub fn pipe_closed(&mut self) {
        self.closed_pipes += 1;
    }

    pub fn closed_pipes(&self) -> u8 {
        self.closed_pipes
    }

    pub fn last_write(&self) -> Instant {
        self.last_write
    }

    pub fn snapshot(&self) -> CaptureSnapshot {
        CaptureSnapshot {
            window: self.tail.window().to_vec(),
            window_starts_mid_line: self.tail.window_starts_mid_line(),
            total_bytes: self.tail.total_bytes(),
            total_lines: self.tail.total_lines(),
            last_write: self.last_write,
            spool_failed: self.spool_failed,
            unsaved_bytes: self.spool.as_ref().map_or(0, OutputSpool::unsaved_bytes),
        }
    }

    pub fn finish(&mut self, limits: OutputLimits) -> (OutputTail, Option<OutputSpool>, bool) {
        self.finished = true;
        (
            std::mem::replace(&mut self.tail, OutputTail::new(limits)),
            self.spool.take(),
            self.spool_failed,
        )
    }
}
