use std::{
    collections::VecDeque,
    io::Write,
    time::{Duration, Instant},
};

use crate::cli_ui::{
    format::{format_bytes, format_rate},
    render::{
        ByteBarLineSpec, ItemBarLineSpec, SpinnerLineSpec, format_plain_stage, max_line_columns,
        render_byte_bar_line, render_item_bar_line, render_spinner_line, sanitize_single_line,
        write_live_line, write_plain_line,
    },
};

const RATE_WINDOW: Duration = Duration::from_secs(2);
const RATE_SAMPLE_MIN_GAP: Duration = Duration::from_millis(40);
const RATE_MIN_ELAPSED_SECS: f64 = 0.05;

pub(super) struct RateTracker {
    samples: VecDeque<(Instant, u64)>,
}

impl RateTracker {
    pub(super) fn new() -> Self {
        Self {
            samples: VecDeque::new(),
        }
    }

    pub(super) fn reset(&mut self) {
        self.samples.clear();
    }

    pub(super) fn record(&mut self, now: Instant, bytes: u64) {
        if self
            .samples
            .back()
            .is_some_and(|&(_, previous_bytes)| bytes < previous_bytes)
        {
            self.samples.clear();
        }
        let should_push = self.samples.back().is_none_or(|&(previous_time, _)| {
            now.saturating_duration_since(previous_time) >= RATE_SAMPLE_MIN_GAP
        });
        if should_push {
            self.samples.push_back((now, bytes));
        }
        while self.samples.len() > 2
            && self
                .samples
                .front()
                .is_some_and(|&(time, _)| now.saturating_duration_since(time) > RATE_WINDOW)
        {
            self.samples.pop_front();
        }
    }

    pub(super) fn bytes_per_second(&self) -> Option<f64> {
        let &(first_time, first_bytes) = self.samples.front()?;
        let &(last_time, last_bytes) = self.samples.back()?;
        let elapsed = last_time
            .saturating_duration_since(first_time)
            .as_secs_f64();
        let delta = last_bytes.saturating_sub(first_bytes);
        if elapsed < RATE_MIN_ELAPSED_SECS || delta == 0 {
            return None;
        }
        Some(delta as f64 / elapsed)
    }
}

pub(super) enum BarMode {
    Idle,
    Spinner,
    Bytes {
        downloaded: u64,
        total_bytes: Option<u64>,
    },
    Items {
        current: u64,
        total_items: u64,
        detail: String,
    },
}

pub(super) struct StatusBarState {
    pub(super) interactive: bool,
    pub(super) step: usize,
    pub(super) total: usize,
    pub(super) label: String,
    pub(super) mode: BarMode,
    pub(super) stage_started: Instant,
    pub(super) frame_index: usize,
    pub(super) last_draw: Option<Instant>,
    pub(super) active_line: bool,
    pub(super) last_announced_stage: Option<(usize, usize)>,
    pub(super) last_announced_line: Option<String>,
    pub(super) rate: RateTracker,
}

impl StatusBarState {
    pub(super) fn new(interactive: bool) -> Self {
        Self {
            interactive,
            step: 0,
            total: 0,
            label: String::new(),
            mode: BarMode::Idle,
            stage_started: Instant::now(),
            frame_index: 0,
            last_draw: None,
            active_line: false,
            last_announced_stage: None,
            last_announced_line: None,
            rate: RateTracker::new(),
        }
    }

    pub(super) fn set_stage(&mut self, step: usize, total: usize, label: &str) {
        let changed_stage = self.step != step || self.total != total;
        self.step = step;
        self.total = total;
        self.label = sanitize_single_line(label);
        if changed_stage {
            self.stage_started = Instant::now();
            self.rate.reset();
        }
    }

    pub(super) fn announce_plain(&mut self, step: usize, total: usize, label: &str) {
        let clean = sanitize_single_line(label);
        let line = format_plain_stage(step, total, &clean);
        if self.last_announced_line.as_deref() == Some(line.as_str()) {
            return;
        }
        write_plain_line(&line);
        self.last_announced_stage = Some((step, total));
        self.last_announced_line = Some(line);
    }

    pub(super) fn draw_active(&mut self, now: Instant) {
        if !self.interactive {
            return;
        }
        let max_cols = max_line_columns();
        let elapsed = now.saturating_duration_since(self.stage_started);
        let line = match &self.mode {
            BarMode::Idle => return,
            BarMode::Spinner => render_spinner_line(&SpinnerLineSpec {
                step: self.step,
                total: self.total,
                label: &self.label,
                extra: None,
                frame_index: self.frame_index,
                elapsed,
                max_cols,
            }),
            BarMode::Bytes {
                downloaded,
                total_bytes,
            } => {
                let rate = self.rate.bytes_per_second();
                match total_bytes {
                    Some(total) => render_byte_bar_line(&ByteBarLineSpec {
                        step: self.step,
                        total: self.total,
                        label: &self.label,
                        downloaded: *downloaded,
                        total_bytes: *total,
                        rate_bps: rate,
                        max_cols,
                    }),
                    None => {
                        let extra = match rate {
                            Some(bps) => {
                                format!("{}  ({})", format_bytes(*downloaded), format_rate(bps))
                            }
                            None => format_bytes(*downloaded),
                        };
                        render_spinner_line(&SpinnerLineSpec {
                            step: self.step,
                            total: self.total,
                            label: &self.label,
                            extra: Some(&extra),
                            frame_index: self.frame_index,
                            elapsed,
                            max_cols,
                        })
                    }
                }
            }
            BarMode::Items {
                current,
                total_items,
                detail,
            } => {
                if *total_items == 0 {
                    render_spinner_line(&SpinnerLineSpec {
                        step: self.step,
                        total: self.total,
                        label: &self.label,
                        extra: (!detail.is_empty()).then_some(detail.as_str()),
                        frame_index: self.frame_index,
                        elapsed,
                        max_cols,
                    })
                } else {
                    render_item_bar_line(&ItemBarLineSpec {
                        step: self.step,
                        total: self.total,
                        label: &self.label,
                        current: *current,
                        total_items: *total_items,
                        detail,
                        max_cols,
                    })
                }
            }
        };
        write_live_line(&line);
        self.active_line = true;
        self.last_draw = Some(now);
    }

    pub(super) fn clear_live_line(&mut self) {
        if self.interactive && self.active_line {
            let mut stderr = std::io::stderr().lock();
            let _ = write!(stderr, "\r\x1b[K\n");
            let _ = stderr.flush();
            self.active_line = false;
        }
    }
}
