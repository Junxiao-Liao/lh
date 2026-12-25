use crate::{
    diff,
    theme::Theme,
    transcript::{block::ToolStatus, markdown::display_width},
    ui::glyphs,
};

pub(super) fn str_field<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    keys: &[&str],
) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| object.get(*key).and_then(serde_json::Value::as_str))
}

pub(super) fn written_paths(object: &serde_json::Map<String, serde_json::Value>) -> String {
    let files = object.get("files").and_then(serde_json::Value::as_array);
    if let Some(files) = files {
        return files
            .iter()
            .filter_map(|file| file.get("path").and_then(serde_json::Value::as_str))
            .collect::<Vec<_>>()
            .join(", ");
    }
    if let Some(diff) = str_field(object, &["diff"]) {
        return diff::parse(diff)
            .files
            .into_iter()
            .map(|file| file.path)
            .collect::<Vec<_>>()
            .join(", ");
    }
    first_line_trimmed(str_field(object, &["path", "file_path", "input"]).unwrap_or_default())
}

pub(super) fn first_line_trimmed(text: &str) -> String {
    text.lines().next().unwrap_or("").trim().to_owned()
}

pub(super) fn first_line_compact(text: &str, max_chars: usize) -> String {
    let single = text.lines().next().unwrap_or("").trim();
    if single.chars().count() <= max_chars {
        single.to_owned()
    } else {
        let prefix: String = single.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{prefix}…")
    }
}

pub(super) fn truncate_with_ellipsis(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if display_width(text) < width {
        return format!("{text}…");
    }
    truncate(text, width)
}

pub(super) fn status_glyph(
    status: ToolStatus,
    theme: &Theme,
    tick: u64,
) -> (&'static str, ratatui::style::Color) {
    match status {
        ToolStatus::Running => (
            glyphs::SPINNER_FRAMES
                .get((tick as usize / 2) % glyphs::SPINNER_FRAMES.len())
                .copied()
                .unwrap_or("⠋"),
            theme.accent,
        ),
        ToolStatus::Background => (glyphs::BACKGROUND, theme.text_muted),
        ToolStatus::Completed => (glyphs::OK, theme.success),
        ToolStatus::Failed => (glyphs::FAIL, theme.error),
        ToolStatus::Rejected => (glyphs::FAIL, theme.warning),
        ToolStatus::Interrupted => (glyphs::INTERRUPTED, theme.warning),
        ToolStatus::Unknown => (glyphs::INFO, theme.text_muted),
    }
}

pub(super) fn format_duration(duration_ms: u64) -> String {
    if duration_ms < 1000 {
        format!("{duration_ms}ms")
    } else {
        format!("{:.1}s", duration_ms as f64 / 1000.0)
    }
}

pub(super) fn truncate(text: &str, width: usize) -> String {
    if display_width(text) <= width {
        return text.to_owned();
    }
    let mut result = String::new();
    let mut used = 0;
    for character in text.chars() {
        let char_width = unicode_width::UnicodeWidthChar::width(character).unwrap_or(0);
        if used + char_width > width.saturating_sub(1) {
            break;
        }
        result.push(character);
        used += char_width;
    }
    result.push('…');
    result
}
