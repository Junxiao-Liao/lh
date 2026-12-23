use std::{
    collections::VecDeque,
    io::{IsTerminal, Write},
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

const PROGRESS_REDRAW_INTERVAL: Duration = Duration::from_millis(50);
const SPINNER_TICK_INTERVAL: Duration = Duration::from_millis(80);
const RATE_WINDOW: Duration = Duration::from_secs(2);
const RATE_SAMPLE_MIN_GAP: Duration = Duration::from_millis(40);
const RATE_MIN_ELAPSED_SECS: f64 = 0.05;
const DEFAULT_TERMINAL_WIDTH: usize = 80;
const MAX_BAR_WIDTH: usize = 20;
const MIN_BAR_WIDTH: usize = 6;
const SPINNER_FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub fn colors_enabled(is_terminal: bool) -> bool {
    is_terminal && std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty())
}

pub fn format_stage(step: usize, total: usize, label: &str, styled: bool) -> String {
    let prefix = ansi_wrap("1;36", &format!("[{step}/{total}]"), styled);
    format!("{prefix} {label}")
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let value = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if value < MB {
        format!("{:.1} KB", value / KB)
    } else if value < GB {
        format!("{:.1} MB", value / MB)
    } else {
        format!("{:.1} GB", value / GB)
    }
}

pub fn format_rate(bytes_per_sec: f64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    if bytes_per_sec >= GB {
        format!("{:.1} GB/s", bytes_per_sec / GB)
    } else if bytes_per_sec >= MB {
        format!("{:.1} MB/s", bytes_per_sec / MB)
    } else if bytes_per_sec >= KB {
        format!("{:.1} KB/s", bytes_per_sec / KB)
    } else {
        format!("{:.0} B/s", bytes_per_sec.max(0.0))
    }
}

pub fn format_elapsed(duration: Duration) -> String {
    let secs = duration.as_secs_f64();
    if secs < 60.0 {
        format!("{secs:.1}s")
    } else {
        let total_secs = duration.as_secs();
        let mins = total_secs / 60;
        let rem_secs = total_secs % 60;
        format!("{mins}m {rem_secs:02}s")
    }
}

pub fn format_progress_bar(
    downloaded: u64,
    total: Option<u64>,
    width: usize,
    styled: bool,
) -> String {
    match total.filter(|&bytes| bytes > 0) {
        Some(total_bytes) => {
            let clamped = downloaded.min(total_bytes);
            let ratio = clamped as f64 / total_bytes as f64;
            let percent = ((ratio * 100.0).round() as usize).min(100);
            let bar = render_bar_glyphs(ratio, width, styled);
            format!(
                "[{bar}] {percent:>3}% ({} / {})",
                format_bytes(clamped),
                format_bytes(total_bytes)
            )
        }
        None => ansi_wrap(
            "36",
            rust_i18n::t!(
                crate::strings::DOWNLOAD_PROGRESS,
                size = format_bytes(downloaded)
            )
            .as_ref(),
            styled,
        ),
    }
}

pub fn format_ok(text: &str, styled: bool) -> String {
    format_glyph_line("32", "✓", text, styled)
}

pub fn format_warn(text: &str, styled: bool) -> String {
    format_glyph_line("33", "!", text, styled)
}

pub fn format_note(text: &str, styled: bool) -> String {
    if styled {
        ansi_wrap("2", &format!("· {text}"), true)
    } else {
        text.to_owned()
    }
}

pub fn format_heading(text: &str, styled: bool) -> String {
    ansi_wrap("1", text, styled)
}

pub fn format_muted(text: &str, styled: bool) -> String {
    ansi_wrap("2", text, styled)
}

pub fn format_tone(code: &str, text: &str, styled: bool) -> String {
    ansi_wrap(code, text, styled)
}

struct RateTracker {
    samples: VecDeque<(Instant, u64)>,
}

impl RateTracker {
    fn new() -> Self {
        Self {
            samples: VecDeque::new(),
        }
    }

    fn reset(&mut self) {
        self.samples.clear();
    }

    fn record(&mut self, now: Instant, bytes: u64) {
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

    fn bytes_per_second(&self) -> Option<f64> {
        let &(first_time, first_bytes) = self.samples.front()?;
        let &(last_time, last_bytes) = self.samples.back()?;
        let elapsed = last_time.saturating_duration_since(first_time).as_secs_f64();
        let delta = last_bytes.saturating_sub(first_bytes);
        if elapsed < RATE_MIN_ELAPSED_SECS || delta == 0 {
            return None;
        }
        Some(delta as f64 / elapsed)
    }
}

enum BarMode {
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

struct StatusBarState {
    interactive: bool,
    step: usize,
    total: usize,
    label: String,
    mode: BarMode,
    stage_started: Instant,
    frame_index: usize,
    last_draw: Option<Instant>,
    active_line: bool,
    last_announced_stage: Option<(usize, usize)>,
    last_announced_line: Option<String>,
    rate: RateTracker,
}

impl StatusBarState {
    fn new(interactive: bool) -> Self {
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

    fn set_stage(&mut self, step: usize, total: usize, label: &str) {
        let changed_stage = self.step != step || self.total != total;
        self.step = step;
        self.total = total;
        self.label = sanitize_single_line(label);
        if changed_stage {
            self.stage_started = Instant::now();
            self.rate.reset();
        }
    }

    fn announce_plain(&mut self, step: usize, total: usize, label: &str) {
        let clean = sanitize_single_line(label);
        let line = format_plain_stage(step, total, &clean);
        if self.last_announced_line.as_deref() == Some(line.as_str()) {
            return;
        }
        write_plain_line(&line);
        self.last_announced_stage = Some((step, total));
        self.last_announced_line = Some(line);
    }

    fn draw_active(&mut self, now: Instant) {
        if !self.interactive {
            return;
        }
        let max_cols = max_line_columns();
        let line = match &self.mode {
            BarMode::Idle => return,
            BarMode::Spinner => render_spinner_line(
                self.step,
                self.total,
                &self.label,
                None,
                self.frame_index,
                now.saturating_duration_since(self.stage_started),
                max_cols,
            ),
            BarMode::Bytes {
                downloaded,
                total_bytes,
            } => {
                let rate = self.rate.bytes_per_second();
                match total_bytes {
                    Some(total) => render_byte_bar_line(
                        self.step,
                        self.total,
                        &self.label,
                        *downloaded,
                        *total,
                        rate,
                        max_cols,
                    ),
                    None => {
                        let extra = match rate {
                            Some(bps) => {
                                format!("{}  ({})", format_bytes(*downloaded), format_rate(bps))
                            }
                            None => format_bytes(*downloaded),
                        };
                        render_spinner_line(
                            self.step,
                            self.total,
                            &self.label,
                            Some(&extra),
                            self.frame_index,
                            now.saturating_duration_since(self.stage_started),
                            max_cols,
                        )
                    }
                }
            }
            BarMode::Items {
                current,
                total_items,
                detail,
            } => {
                if *total_items == 0 {
                    render_spinner_line(
                        self.step,
                        self.total,
                        &self.label,
                        (!detail.is_empty()).then_some(detail.as_str()),
                        self.frame_index,
                        now.saturating_duration_since(self.stage_started),
                        max_cols,
                    )
                } else {
                    render_item_bar_line(
                        self.step,
                        self.total,
                        &self.label,
                        *current,
                        *total_items,
                        detail,
                        max_cols,
                    )
                }
            }
        };
        write_live_line(&line);
        self.active_line = true;
        self.last_draw = Some(now);
    }

    fn clear_live_line(&mut self) {
        if self.interactive && self.active_line {
            let mut stderr = std::io::stderr().lock();
            let _ = write!(stderr, "\r\x1b[K\n");
            let _ = stderr.flush();
            self.active_line = false;
        }
    }
}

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
                    || state
                        .last_draw
                        .is_none_or(|previous| now.saturating_duration_since(previous) >= PROGRESS_REDRAW_INTERVAL);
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
        self.finish_with_glyph(step, total, "32", "✓", label, false);
    }

    pub fn finish_warn(&self, step: usize, total: usize, label: &str) {
        self.finish_with_glyph(step, total, "33", "!", label, true);
    }

    pub fn finish_err(&self, step: usize, total: usize, label: &str) {
        self.finish_with_glyph(step, total, "31", "✗", label, true);
    }

    fn finish_with_glyph(
        &self,
        step: usize,
        total: usize,
        code: &str,
        glyph: &str,
        label: &str,
        always_if_distinct: bool,
    ) {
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

fn max_line_columns() -> usize {
    crossterm::terminal::size()
        .map(|(cols, _)| usize::from(cols))
        .ok()
        .filter(|&cols| cols > 0)
        .unwrap_or(DEFAULT_TERMINAL_WIDTH)
        .saturating_sub(1)
        .max(1)
}

fn format_plain_stage(step: usize, total: usize, label: &str) -> String {
    if total > 0 {
        format!("[{step}/{total}] {label}")
    } else {
        label.to_owned()
    }
}

fn stage_prefix(step: usize, total: usize, styled: bool) -> (String, String) {
    if total == 0 {
        return (String::new(), String::new());
    }
    let plain = format!("[{step}/{total}] ");
    let rendered = if styled {
        format!("{} ", ansi_wrap("1;36", &format!("[{step}/{total}]"), true))
    } else {
        plain.clone()
    };
    (plain, rendered)
}

fn fit_simple_line(
    step: usize,
    total: usize,
    styled_glyph: &str,
    label: &str,
    max_cols: usize,
) -> String {
    let (prefix_plain, prefix_styled) = stage_prefix(step, total, true);
    let glyph_plain_width = if styled_glyph.is_empty() { 0 } else { 2 };
    let fixed_width = prefix_plain.width() + glyph_plain_width;
    if fixed_width + label.width() <= max_cols {
        return if styled_glyph.is_empty() {
            format!("{prefix_styled}{label}")
        } else {
            format!("{prefix_styled}{styled_glyph} {label}")
        };
    }
    if fixed_width < max_cols {
        let clamped = truncate_to_width(label, max_cols - fixed_width);
        return if styled_glyph.is_empty() {
            format!("{prefix_styled}{clamped}")
        } else {
            format!("{prefix_styled}{styled_glyph} {clamped}")
        };
    }
    truncate_to_width(&format!("{prefix_plain}{label}"), max_cols)
}

fn render_spinner_line(
    step: usize,
    total: usize,
    label: &str,
    extra: Option<&str>,
    frame_index: usize,
    elapsed: Duration,
    max_cols: usize,
) -> String {
    let (prefix_plain, prefix_styled) = stage_prefix(step, total, true);
    let frame = SPINNER_FRAMES[frame_index % SPINNER_FRAMES.len()];
    let frame_styled = ansi_wrap("36", frame, true);
    let frame_width = frame.width() + 1;
    let body = match extra {
        Some(detail) => format!("{label}  {detail}"),
        None => {
            if label.ends_with("...") || label.ends_with('…') {
                label.to_owned()
            } else {
                format!("{label}...")
            }
        }
    };
    let elapsed_text = format_elapsed(elapsed);
    let elapsed_styled = ansi_wrap("2", &elapsed_text, true);
    let full_width = prefix_plain.width() + frame_width + body.width() + 1 + elapsed_text.width();
    if full_width <= max_cols {
        return format!("{prefix_styled}{frame_styled} {body} {elapsed_styled}");
    }
    let no_elapsed_width = prefix_plain.width() + frame_width + body.width();
    if no_elapsed_width <= max_cols {
        return format!("{prefix_styled}{frame_styled} {body}");
    }
    let fixed_width = prefix_plain.width() + frame_width;
    if fixed_width < max_cols {
        let clamped = truncate_to_width(&body, max_cols - fixed_width);
        return format!("{prefix_styled}{frame_styled} {clamped}");
    }
    truncate_to_width(&format!("{prefix_plain}{frame} {body}"), max_cols)
}

fn render_byte_bar_line(
    step: usize,
    total: usize,
    label: &str,
    downloaded: u64,
    total_bytes: u64,
    rate_bps: Option<f64>,
    max_cols: usize,
) -> String {
    let clamped = downloaded.min(total_bytes);
    let ratio = if total_bytes > 0 {
        clamped as f64 / total_bytes as f64
    } else {
        0.0
    };
    let detail = format!("{} / {}", format_bytes(clamped), format_bytes(total_bytes));
    let rate = rate_bps.map(|bps| format!("({})", format_rate(bps)));
    render_determinate_line(
        step,
        total,
        label,
        ratio,
        &detail,
        rate.as_deref(),
        max_cols,
    )
}

fn render_item_bar_line(
    step: usize,
    total: usize,
    label: &str,
    current: u64,
    total_items: u64,
    detail: &str,
    max_cols: usize,
) -> String {
    let clamped = current.min(total_items);
    let ratio = if total_items > 0 {
        clamped as f64 / total_items as f64
    } else {
        0.0
    };
    let fallback_detail;
    let display_detail = if detail.is_empty() {
        fallback_detail = format!("({clamped} / {total_items})");
        fallback_detail.as_str()
    } else {
        detail
    };
    render_determinate_line(step, total, label, ratio, display_detail, None, max_cols)
}

fn render_determinate_line(
    step: usize,
    total: usize,
    label: &str,
    ratio: f64,
    detail: &str,
    rate: Option<&str>,
    max_cols: usize,
) -> String {
    let (prefix_plain, prefix_styled) = stage_prefix(step, total, true);
    let pct = ((ratio.clamp(0.0, 1.0) * 100.0).round() as usize).min(100);
    let pct_text = format!("{pct:>3}%");

    let suffix_candidates = [
        rate.map(|r| format!("  {pct_text}  {detail}  {r}")),
        Some(format!("  {pct_text}  {detail}")),
        Some(format!("  {pct_text}")),
    ];

    for suffix in suffix_candidates.into_iter().flatten() {
        let fixed_width = prefix_plain.width() + label.width() + 2 + 2 + suffix.width();
        if fixed_width + MIN_BAR_WIDTH <= max_cols {
            let bar_width = (max_cols - fixed_width).min(MAX_BAR_WIDTH);
            let bar = render_bar_glyphs(ratio, bar_width, true);
            return format!("{prefix_styled}{label}  [{bar}]{suffix}");
        }
    }

    for suffix in [
        format!("  {pct_text}  {detail}"),
        format!("  {pct_text}"),
    ] {
        let total_width = prefix_plain.width() + label.width() + suffix.width();
        if total_width <= max_cols {
            return format!("{prefix_styled}{label}{suffix}");
        }
    }

    let pct_suffix = format!(" {pct_text}");
    let fixed_width = prefix_plain.width() + pct_suffix.width();
    if fixed_width < max_cols {
        let clamped_label = truncate_to_width(label, max_cols - fixed_width);
        return format!("{prefix_styled}{clamped_label}{pct_suffix}");
    }
    truncate_to_width(&format!("{prefix_plain}{label}{pct_suffix}"), max_cols)
}

fn render_bar_glyphs(ratio: f64, width: usize, styled: bool) -> String {
    let filled = ((ratio.clamp(0.0, 1.0) * width as f64).round() as usize).min(width);
    let empty = width.saturating_sub(filled);
    let filled_bar = ansi_wrap("36", &"█".repeat(filled), styled);
    let empty_bar = ansi_wrap("2", &"░".repeat(empty), styled);
    format!("{filled_bar}{empty_bar}")
}

fn truncate_to_width(text: &str, max_width: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let ch_width = ch.width().unwrap_or(0);
        if used + ch_width > max_width {
            break;
        }
        out.push(ch);
        used += ch_width;
    }
    out
}

fn sanitize_single_line(text: &str) -> String {
    text.chars()
        .map(|ch| if matches!(ch, '\r' | '\n') { ' ' } else { ch })
        .collect()
}

fn write_live_line(line: &str) {
    let mut stderr = std::io::stderr().lock();
    let _ = write!(stderr, "\r\x1b[K{line}");
    let _ = stderr.flush();
}

fn write_plain_line(line: &str) {
    let mut stderr = std::io::stderr().lock();
    let _ = writeln!(stderr, "{line}");
    let _ = stderr.flush();
}

fn format_glyph_line(code: &str, glyph: &str, text: &str, styled: bool) -> String {
    if styled {
        format!("{} {text}", ansi_wrap(code, glyph, true))
    } else {
        text.to_owned()
    }
}

fn ansi_wrap(code: &str, text: &str, styled: bool) -> String {
    if styled {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_owned()
    }
}
