mod state;

use std::{
    io::{IsTerminal, Write},
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use self::state::{BarMode, StatusBarState};
use super::{
    format::{ansi_wrap, colors_enabled},
    render::{
        fit_simple_line, format_plain_stage, max_line_columns, sanitize_single_line,
        write_plain_line,
    },
};

const PROGRESS_REDRAW_INTERVAL: Duration = Duration::from_millis(50);
const SPINNER_TICK_INTERVAL: Duration = Duration::from_millis(80);

struct SpinnerThread {
    stop: mpsc::Sender<()>,
    handle: JoinHandle<()>,
}

pub struct CliStatusBar {
    state: Arc<Mutex<StatusBarState>>,
    spinner: Mutex<Option<SpinnerThread>>,
}

impl CliStatusBar {
    pub fn stderr() -> Self {
        let interactive = colors_enabled(std::io::stderr().is_terminal());
        Self {
            state: Arc::new(Mutex::new(StatusBarState::new(interactive))),
            spinner: Mutex::new(None),
        }
    }

    pub fn is_interactive(&self) -> bool {
        lock_unpoisoned(&self.state).interactive
    }

    pub fn announce_stage(&self, step: usize, total: usize, label: &str) {
        self.stop_spinner();
        let mut state = lock_unpoisoned(&self.state);
        state.clear_live_line();
        state.set_stage(step, total, label);
        state.mode = BarMode::Idle;
        state.last_draw = None;
        if state.interactive {
            let clamped = fit_simple_line(step, total, "", &state.label, max_line_columns());
            write_plain_line(&clamped);
            state.last_announced_stage = Some((step, total));
            state.last_announced_line = Some(format_plain_stage(step, total, &state.label));
        } else {
            state.announce_plain(step, total, label);
        }
    }

    pub fn start_spinner(&self, step: usize, total: usize, label: &str) {
        let interactive = {
            let mut state = lock_unpoisoned(&self.state);
            state.set_stage(step, total, label);
            state.stage_started = Instant::now();
            state.rate.reset();
            state.mode = BarMode::Spinner;
            state.last_draw = None;
            if state.interactive {
                state.draw_active(Instant::now());
            } else {
                state.announce_plain(step, total, label);
            }
            state.interactive
        };
        if interactive {
            self.ensure_spinner_running();
        }
    }

    pub fn update_spinner(&self, step: usize, total: usize, label: &str) {
        let interactive = {
            let mut state = lock_unpoisoned(&self.state);
            state.set_stage(step, total, label);
            state.mode = BarMode::Spinner;
            if state.interactive {
                state.draw_active(Instant::now());
            } else {
                state.announce_plain(step, total, label);
            }
            state.interactive
        };
        if interactive {
            self.ensure_spinner_running();
        }
    }

    pub fn start_bytes(&self, step: usize, total: usize, label: &str, total_bytes: Option<u64>) {
        let total_clean = total_bytes.filter(|&bytes| bytes > 0);
        if total_clean.is_some() {
            self.stop_spinner();
        }
        let need_spinner = {
            let mut state = lock_unpoisoned(&self.state);
            state.set_stage(step, total, label);
            state.stage_started = Instant::now();
            state.rate.reset();
            state.mode = BarMode::Bytes {
                downloaded: 0,
                total_bytes: total_clean,
            };
            state.last_draw = None;
            if state.interactive {
                state.draw_active(Instant::now());
            } else {
                state.announce_plain(step, total, label);
            }
            state.interactive && total_clean.is_none()
        };
        if need_spinner {
            self.ensure_spinner_running();
        }
    }

    pub fn set_bytes(&self, downloaded: u64, total_bytes: Option<u64>) {
        self.apply_bytes(None, downloaded, total_bytes);
    }

    pub fn set_bytes_with_label(
        &self,
        step: usize,
        total: usize,
        label: &str,
        downloaded: u64,
        total_bytes: Option<u64>,
    ) {
        self.apply_bytes(Some((step, total, label)), downloaded, total_bytes);
    }

    fn apply_bytes(
        &self,
        stage_update: Option<(usize, usize, &str)>,
        downloaded: u64,
        total_bytes: Option<u64>,
    ) {
        let total_clean = total_bytes.filter(|&bytes| bytes > 0);
        if total_clean.is_some() {
            self.stop_spinner();
        }
        let need_spinner = {
            let mut state = lock_unpoisoned(&self.state);
            let mut stage_changed = false;
            if let Some((step, total, label)) = stage_update {
                let previous_stage = (state.step, state.total);
                let previous_label = state.label.clone();
                state.set_stage(step, total, label);
                stage_changed = previous_stage != (step, total) || previous_label != state.label;
            }
            let now = Instant::now();
            state.rate.record(now, downloaded);
            let mode_changed = !matches!(state.mode, BarMode::Bytes { .. });
            state.mode = BarMode::Bytes {
                downloaded,
                total_bytes: total_clean,
            };
            if state.interactive {
                let finished = total_clean.is_some_and(|total| downloaded >= total);
                let due = mode_changed
                    || stage_changed
                    || finished
                    || state.last_draw.is_none_or(|previous| {
                        now.saturating_duration_since(previous) >= PROGRESS_REDRAW_INTERVAL
                    });
                if due {
                    state.draw_active(now);
                }
            } else if state.last_announced_stage != Some((state.step, state.total)) {
                let step = state.step;
                let total = state.total;
                let label = state.label.clone();
                state.announce_plain(step, total, &label);
            }
            state.interactive && total_clean.is_none()
        };
        if need_spinner {
            self.ensure_spinner_running();
        }
    }

    pub fn start_items(&self, step: usize, total: usize, label: &str, total_items: u64) {
        if total_items > 0 {
            self.stop_spinner();
        }
        let need_spinner = {
            let mut state = lock_unpoisoned(&self.state);
            state.set_stage(step, total, label);
            state.stage_started = Instant::now();
            state.rate.reset();
            state.mode = BarMode::Items {
                current: 0,
                total_items,
                detail: String::new(),
            };
            state.last_draw = None;
            if state.interactive {
                state.draw_active(Instant::now());
            } else {
                state.announce_plain(step, total, label);
            }
            state.interactive && total_items == 0
        };
        if need_spinner {
            self.ensure_spinner_running();
        }
    }

    pub fn set_item_progress(&self, current: u64, total_items: u64, detail: &str) {
        if total_items > 0 {
            self.stop_spinner();
        }
        let need_spinner = {
            let mut state = lock_unpoisoned(&self.state);
            let now = Instant::now();
            let clean_detail = sanitize_single_line(detail);
            let was_other = !matches!(state.mode, BarMode::Items { .. });
            state.mode = BarMode::Items {
                current,
                total_items,
                detail: clean_detail,
            };
            if state.interactive {
                let finished = total_items > 0 && current >= total_items;
                let due = was_other
                    || finished
                    || state.last_draw.is_none_or(|previous| {
                        now.saturating_duration_since(previous) >= PROGRESS_REDRAW_INTERVAL
                    });
                if due {
                    state.draw_active(now);
                }
            } else if state.last_announced_stage != Some((state.step, state.total)) {
                let step = state.step;
                let total = state.total;
                let label = state.label.clone();
                state.announce_plain(step, total, &label);
            }
            state.interactive && total_items == 0
        };
        if need_spinner {
            self.ensure_spinner_running();
        }
    }

    pub fn finish_ok(&self, step: usize, total: usize, label: &str) {
        self.finish_with_glyph(step, total, ("32", "✓"), label, false);
    }

    pub fn finish_warn(&self, step: usize, total: usize, label: &str) {
        self.finish_with_glyph(step, total, ("33", "!"), label, true);
    }

    pub fn finish_err(&self, step: usize, total: usize, label: &str) {
        self.finish_with_glyph(step, total, ("31", "✗"), label, true);
    }

    fn finish_with_glyph(
        &self,
        step: usize,
        total: usize,
        badge: (&str, &str),
        label: &str,
        always_if_distinct: bool,
    ) {
        let (code, glyph) = badge;
        self.stop_spinner();
        let mut state = lock_unpoisoned(&self.state);
        let clean = sanitize_single_line(label);
        state.step = step;
        state.total = total;
        state.label = clean.clone();
        state.mode = BarMode::Idle;
        state.rate.reset();
        state.last_draw = None;
        if state.interactive {
            let styled_glyph = ansi_wrap(code, glyph, true);
            let line = fit_simple_line(step, total, &styled_glyph, &clean, max_line_columns());
            let mut stderr = std::io::stderr().lock();
            let _ = writeln!(stderr, "\r\x1b[K{line}");
            let _ = stderr.flush();
            state.active_line = false;
            state.last_announced_stage = Some((step, total));
            state.last_announced_line = Some(format_plain_stage(step, total, &clean));
        } else if always_if_distinct || state.last_announced_stage != Some((step, total)) {
            state.announce_plain(step, total, &clean);
        }
    }

    fn ensure_spinner_running(&self) {
        let mut guard = lock_unpoisoned(&self.spinner);
        if guard.is_some() {
            return;
        }
        let (stop_tx, stop_rx) = mpsc::channel();
        let state = Arc::clone(&self.state);
        let handle = thread::spawn(move || {
            loop {
                match stop_rx.recv_timeout(SPINNER_TICK_INTERVAL) {
                    Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        let mut guard = lock_unpoisoned(&state);
                        let should_tick = matches!(
                            guard.mode,
                            BarMode::Spinner
                                | BarMode::Bytes {
                                    total_bytes: None,
                                    ..
                                }
                                | BarMode::Items { total_items: 0, .. }
                        );
                        if !guard.interactive || !should_tick {
                            continue;
                        }
                        guard.frame_index = guard.frame_index.wrapping_add(1);
                        guard.draw_active(Instant::now());
                    }
                }
            }
        });
        *guard = Some(SpinnerThread {
            stop: stop_tx,
            handle,
        });
    }

    fn stop_spinner(&self) {
        let active = lock_unpoisoned(&self.spinner).take();
        if let Some(spinner) = active {
            let _ = spinner.stop.send(());
            let _ = spinner.handle.join();
        }
    }
}

impl Drop for CliStatusBar {
    fn drop(&mut self) {
        self.stop_spinner();
        let mut state = lock_unpoisoned(&self.state);
        state.clear_live_line();
    }
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
