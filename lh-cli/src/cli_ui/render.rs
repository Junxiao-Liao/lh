use std::{io::Write, time::Duration};

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::format::{ansi_wrap, format_bytes, format_elapsed, format_rate, render_bar_glyphs};

const DEFAULT_TERMINAL_WIDTH: usize = 80;
const ECHOED_CTRL_C_WIDTH: usize = 2;
const MAX_BAR_WIDTH: usize = 20;
const MIN_BAR_WIDTH: usize = 6;
const SPINNER_FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub(super) fn max_line_columns() -> usize {
    crossterm::terminal::size()
        .map(|(cols, _)| usize::from(cols))
        .ok()
        .filter(|&cols| cols > 0)
        .unwrap_or(DEFAULT_TERMINAL_WIDTH)
        .saturating_sub(ECHOED_CTRL_C_WIDTH)
        .max(1)
}

pub(super) fn format_plain_stage(step: usize, total: usize, label: &str) -> String {
    if total > 1 {
        format!("[{step}/{total}] {label}")
    } else {
        label.to_owned()
    }
}

fn stage_prefix(step: usize, total: usize, styled: bool) -> (String, String) {
    if total <= 1 {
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

pub(super) fn fit_simple_line(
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

pub(super) struct SpinnerLineSpec<'a> {
    pub(super) step: usize,
    pub(super) total: usize,
    pub(super) label: &'a str,
    pub(super) extra: Option<&'a str>,
    pub(super) frame_index: usize,
    pub(super) elapsed: Duration,
    pub(super) max_cols: usize,
}

pub(super) fn render_spinner_line(spec: &SpinnerLineSpec<'_>) -> String {
    let (prefix_plain, prefix_styled) = stage_prefix(spec.step, spec.total, true);
    let frame = SPINNER_FRAMES
        .get(spec.frame_index % SPINNER_FRAMES.len())
        .copied()
        .unwrap_or("|");
    let frame_styled = ansi_wrap("36", frame, true);
    let frame_width = frame.width() + 1;
    let body = match spec.extra {
        Some(detail) => format!("{}  {detail}", spec.label),
        None => {
            if spec.label.ends_with("...") || spec.label.ends_with('…') {
                spec.label.to_owned()
            } else {
                format!("{}...", spec.label)
            }
        }
    };
    let elapsed_text = format_elapsed(spec.elapsed);
    let elapsed_styled = ansi_wrap("2", &elapsed_text, true);
    let full_width = prefix_plain.width() + frame_width + body.width() + 1 + elapsed_text.width();
    if full_width <= spec.max_cols {
        return format!("{prefix_styled}{frame_styled} {body} {elapsed_styled}");
    }
    let no_elapsed_width = prefix_plain.width() + frame_width + body.width();
    if no_elapsed_width <= spec.max_cols {
        return format!("{prefix_styled}{frame_styled} {body}");
    }
    let fixed_width = prefix_plain.width() + frame_width;
    if fixed_width < spec.max_cols {
        let clamped = truncate_to_width(&body, spec.max_cols - fixed_width);
        return format!("{prefix_styled}{frame_styled} {clamped}");
    }
    truncate_to_width(&format!("{prefix_plain}{frame} {body}"), spec.max_cols)
}

pub(super) struct ByteBarLineSpec<'a> {
    pub(super) step: usize,
    pub(super) total: usize,
    pub(super) label: &'a str,
    pub(super) downloaded: u64,
    pub(super) total_bytes: u64,
    pub(super) rate_bps: Option<f64>,
    pub(super) max_cols: usize,
}

pub(super) fn render_byte_bar_line(spec: &ByteBarLineSpec<'_>) -> String {
    let clamped = spec.downloaded.min(spec.total_bytes);
    let ratio = if spec.total_bytes > 0 {
        clamped as f64 / spec.total_bytes as f64
    } else {
        0.0
    };
    let detail = format!(
        "{} / {}",
        format_bytes(clamped),
        format_bytes(spec.total_bytes)
    );
    let rate = spec.rate_bps.map(|bps| format!("({})", format_rate(bps)));
    render_determinate_line(&DeterminateLineSpec {
        step: spec.step,
        total: spec.total,
        label: spec.label,
        ratio,
        detail: &detail,
        rate: rate.as_deref(),
        max_cols: spec.max_cols,
    })
}

pub(super) struct ItemBarLineSpec<'a> {
    pub(super) step: usize,
    pub(super) total: usize,
    pub(super) label: &'a str,
    pub(super) current: u64,
    pub(super) total_items: u64,
    pub(super) detail: &'a str,
    pub(super) max_cols: usize,
}

pub(super) fn render_item_bar_line(spec: &ItemBarLineSpec<'_>) -> String {
    let clamped = spec.current.min(spec.total_items);
    let ratio = if spec.total_items > 0 {
        clamped as f64 / spec.total_items as f64
    } else {
        0.0
    };
    let fallback_detail;
    let display_detail = if spec.detail.is_empty() {
        fallback_detail = format!("({clamped} / {})", spec.total_items);
        fallback_detail.as_str()
    } else {
        spec.detail
    };
    render_determinate_line(&DeterminateLineSpec {
        step: spec.step,
        total: spec.total,
        label: spec.label,
        ratio,
        detail: display_detail,
        rate: None,
        max_cols: spec.max_cols,
    })
}

struct DeterminateLineSpec<'a> {
    step: usize,
    total: usize,
    label: &'a str,
    ratio: f64,
    detail: &'a str,
    rate: Option<&'a str>,
    max_cols: usize,
}

fn render_determinate_line(spec: &DeterminateLineSpec<'_>) -> String {
    let (prefix_plain, prefix_styled) = stage_prefix(spec.step, spec.total, true);
    let pct = ((spec.ratio.clamp(0.0, 1.0) * 100.0).round() as usize).min(100);
    let pct_text = format!("{pct:>3}%");

    let suffix_candidates = [
        spec.rate
            .map(|r| format!("  {pct_text}  {}  {r}", spec.detail)),
        Some(format!("  {pct_text}  {}", spec.detail)),
        Some(format!("  {pct_text}")),
    ];

    for suffix in suffix_candidates.into_iter().flatten() {
        let fixed_width = prefix_plain.width() + spec.label.width() + 2 + 2 + suffix.width();
        if fixed_width + MIN_BAR_WIDTH <= spec.max_cols {
            let bar_width = (spec.max_cols - fixed_width).min(MAX_BAR_WIDTH);
            let bar = render_bar_glyphs(spec.ratio, bar_width, true);
            return format!("{prefix_styled}{}  [{bar}]{suffix}", spec.label);
        }
    }

    for suffix in [
        format!("  {pct_text}  {}", spec.detail),
        format!("  {pct_text}"),
    ] {
        let total_width = prefix_plain.width() + spec.label.width() + suffix.width();
        if total_width <= spec.max_cols {
            return format!("{prefix_styled}{}{suffix}", spec.label);
        }
    }

    let pct_suffix = format!(" {pct_text}");
    let fixed_width = prefix_plain.width() + pct_suffix.width();
    if fixed_width < spec.max_cols {
        let clamped_label = truncate_to_width(spec.label, spec.max_cols - fixed_width);
        return format!("{prefix_styled}{clamped_label}{pct_suffix}");
    }
    truncate_to_width(
        &format!("{prefix_plain}{}{pct_suffix}", spec.label),
        spec.max_cols,
    )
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

pub(super) fn sanitize_single_line(text: &str) -> String {
    text.chars()
        .map(|ch| if matches!(ch, '\r' | '\n') { ' ' } else { ch })
        .collect()
}

pub(super) fn write_live_line(line: &str) {
    let mut stderr = std::io::stderr().lock();
    let _ = write!(stderr, "\r\x1b[K{line}");
    let _ = stderr.flush();
}

pub(super) fn write_plain_line(line: &str) {
    let mut stderr = std::io::stderr().lock();
    let _ = writeln!(stderr, "{line}");
    let _ = stderr.flush();
}
