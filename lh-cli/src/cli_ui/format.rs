use std::time::Duration;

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

pub(super) fn render_bar_glyphs(ratio: f64, width: usize, styled: bool) -> String {
    let filled = ((ratio.clamp(0.0, 1.0) * width as f64).round() as usize).min(width);
    let empty = width.saturating_sub(filled);
    let filled_bar = ansi_wrap("36", &"█".repeat(filled), styled);
    let empty_bar = ansi_wrap("2", &"░".repeat(empty), styled);
    format!("{filled_bar}{empty_bar}")
}

fn format_glyph_line(code: &str, glyph: &str, text: &str, styled: bool) -> String {
    if styled {
        format!("{} {text}", ansi_wrap(code, glyph, true))
    } else {
        text.to_owned()
    }
}

pub(super) fn ansi_wrap(code: &str, text: &str, styled: bool) -> String {
    if styled {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_owned()
    }
}
