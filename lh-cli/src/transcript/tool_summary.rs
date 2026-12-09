use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    block::ToolStatus,
    markdown::{display_width, wrap_with_joins},
    rendered_line::RenderedLine,
    strings::{BACKGROUND, FULL_OUTPUT, RUNNING},
};
use crate::{
    diff,
    theme::Theme,
    ui::glyphs::{self, CONTENT_GUTTER, EMPTY_GUTTER},
};

const MAX_FULL_OUTPUT_LINES: usize = 80;
const RUNNING_TAIL_BRIEF: usize = 3;
const RUNNING_TAIL_FULL: usize = 12;

#[allow(clippy::too_many_arguments)]
pub fn render_tool(
    tool_name: &str,
    operation: &str,
    status: ToolStatus,
    duration_ms: u64,
    output: Option<&str>,
    output_file: Option<&str>,
    live_tail: Option<&str>,
    masked: bool,
    brief_mode: bool,
    width: usize,
    theme: &Theme,
    tick: u64,
) -> Vec<RenderedLine> {
    let (glyph, color) = status_glyph(status, theme, tick);
    let summary = summarize_tool(tool_name, operation);
    let args = summary
        .strip_prefix(tool_name)
        .map(str::trim_start)
        .unwrap_or("");
    let duration = format_duration(duration_ms);
    let line_count = output.map(|text| text.lines().count()).unwrap_or(0);
    let masked_tag = if masked {
        " [masked from model · full output saved]"
    } else {
        ""
    };
    let detail = match status {
        ToolStatus::Running => rust_i18n::t!(RUNNING).to_string(),
        ToolStatus::Background => rust_i18n::t!(BACKGROUND).to_string(),
        _ if brief_mode && line_count > 0 => {
            format!("{duration} · {line_count} lines (ctrl+o full){masked_tag}")
        }
        _ => format!("{duration}{masked_tag}"),
    };
    let fold = if brief_mode { glyphs::COLLAPSED } else { glyphs::EXPANDED };
    let available = width.max(1);
    let tool_budget = available.saturating_sub(display_width(args) + display_width(&detail) + 12).max(1);
    let args_budget = available.saturating_sub(display_width(tool_name) + display_width(&detail) + 12).max(1);
    let mut header_spans = vec![
        Span::styled(fold, Style::default().fg(theme.text_faint)),
        Span::styled(format!("{glyph} "), Style::default().fg(color).add_modifier(Modifier::BOLD)),
        Span::styled(
            truncate(tool_name, tool_budget),
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    if !args.is_empty() {
        header_spans.push(Span::raw(" "));
        header_spans.push(Span::styled(
            truncate(args, args_budget),
            Style::default().fg(theme.text_muted),
        ));
    }
    if !detail.is_empty() {
        header_spans.push(Span::styled(
            truncate(&format!(" · {detail}"), available.saturating_sub(8).max(1)),
            Style::default().fg(theme.text_faint),
        ));
    }
    let mut lines = vec![RenderedLine::plain(
        Line::from(header_spans),
        summary,
        4,
        None,
    )];

    if status == ToolStatus::Running {
        if let Some(tail) = live_tail {
            let max_tail = if brief_mode {
                RUNNING_TAIL_BRIEF
            } else {
                RUNNING_TAIL_FULL
            };
            let tail_lines: Vec<&str> = tail
                .lines()
                .rev()
                .take(max_tail)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            for line in tail_lines {
                lines.push(RenderedLine::plain(
                    Line::from(vec![
                        Span::styled(CONTENT_GUTTER, Style::default().fg(theme.text_faint)),
                        Span::styled(
                            truncate(line, width.saturating_sub(2)),
                            Style::default().fg(theme.text_faint),
                        ),
                    ]),
                    line.to_owned(),
                    2,
                    None,
                ));
            }
        }
        return lines;
    }

    if !brief_mode {
        if let Some(output_text) = output {
            if diff::is_unified_diff(output_text) {
                let parsed = diff::parse(output_text);
                let rendered_diff = diff::render(&parsed, width.saturating_sub(2).max(12), theme);
                let raw_lines: Vec<&str> = output_text.lines().collect();
                for (index, diff_line) in rendered_diff.into_iter().take(MAX_FULL_OUTPUT_LINES).enumerate() {
                    let mut spans = vec![Span::styled(
                        CONTENT_GUTTER,
                        Style::default().fg(theme.text_faint),
                    )];
                    spans.extend(diff_line.spans);
                    let src = raw_lines.get(index).copied().unwrap_or("").to_owned();
                    lines.push(RenderedLine::plain(Line::from(spans), src, 2, None));
                }
            } else {
                let raw_lines: Vec<&str> = output_text.lines().collect();
                let shown = raw_lines.len().min(MAX_FULL_OUTPUT_LINES);
                for raw in &raw_lines[..shown] {
                    for (segment, join) in wrap_with_joins(raw, width.saturating_sub(2).max(8)) {
                        lines.push(RenderedLine::plain(
                            Line::from(vec![
                                Span::styled(
                                    CONTENT_GUTTER,
                                    Style::default().fg(theme.text_faint),
                                ),
                                Span::styled(
                                    segment.clone(),
                                    Style::default().fg(theme.text_muted),
                                ),
                            ]),
                            segment,
                            2,
                            join,
                        ));
                    }
                }
                if raw_lines.len() > shown {
                    let hidden = raw_lines.len() - shown;
                    lines.push(RenderedLine::plain(
                        Line::from(Span::styled(
                            format!("{EMPTY_GUTTER}… {hidden} more lines"),
                            Style::default().fg(theme.text_faint),
                        )),
                        String::new(),
                        2,
                        None,
                    ));
                }
            }
        }
        if let Some(path) = output_file {
            lines.push(RenderedLine::plain(
                Line::from(Span::styled(
                    truncate(
                        &format!("{EMPTY_GUTTER}{}", rust_i18n::t!(FULL_OUTPUT, path = path)),
                        width,
                    ),
                    Style::default().fg(theme.text_faint),
                )),
                path.to_owned(),
                2,
                None,
            ));
        }
    }
    lines
}

pub fn summarize_tool(tool_name: &str, operation: &str) -> String {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(operation) else {
        return format!("{tool_name} {}", first_line_compact(operation, 72));
    };
    let Some(object) = value.as_object() else {
        return format!("{tool_name} {}", first_line_compact(operation, 72));
    };
    match tool_name {
        "bash" => object
            .get("command")
            .and_then(serde_json::Value::as_str)
            .map(|cmd| format!("bash {}", first_line_compact(cmd, 80)))
            .unwrap_or_else(|| "bash".to_owned()),
        "read" => {
            let path = str_field(object, &["path", "file_path"]).unwrap_or("?");
            let offset = object.get("offset").and_then(serde_json::Value::as_u64);
            let limit = object.get("limit").and_then(serde_json::Value::as_u64);
            match (offset, limit) {
                (Some(start), Some(count)) => format!("read {path}:{start}-{}", start + count),
                (Some(start), None) => format!("read {path}:{start}+"),
                _ => format!("read {path}"),
            }
        }
        "edit" | "write" => {
            let path = str_field(object, &["path", "file_path"]).unwrap_or("?");
            format!("{tool_name} {path}")
        }
        "web_search" => {
            let query = str_field(object, &["query", "q"]).unwrap_or("?");
            format!("web_search \"{query}\"")
        }
        "web_fetch" => {
            let url = str_field(object, &["url"]).unwrap_or("?");
            format!("web_fetch {url}")
        }
        "memory" => {
            let action = str_field(object, &["action", "op", "operation"]).unwrap_or("update");
            let path = str_field(object, &["path", "name", "title"]).unwrap_or("");
            if path.is_empty() {
                format!("memory {action}")
            } else {
                format!("memory {action} {path}")
            }
        }
        "plan" => {
            let count = object
                .get("entries")
                .and_then(serde_json::Value::as_array)
                .map(Vec::len);
            match count {
                Some(n) => format!("plan ({n} items)"),
                None => "plan".to_owned(),
            }
        }
        "ask" => {
            if let Some(items) = object.get("questions").and_then(serde_json::Value::as_array) {
                let first = items
                    .first()
                    .and_then(serde_json::Value::as_object)
                    .and_then(|item| str_field(item, &["question"]))
                    .unwrap_or("");
                if items.len() > 1 {
                    format!("ask ({} questions)", items.len())
                } else if first.is_empty() {
                    "ask".to_owned()
                } else {
                    format!("ask {}", first_line_compact(first, 72))
                }
            } else {
                let question = str_field(object, &["question"]).unwrap_or("");
                if question.is_empty() {
                    "ask".to_owned()
                } else {
                    format!("ask {}", first_line_compact(question, 72))
                }
            }
        }
        "subtask" => {
            let agent = str_field(object, &["agent"]).unwrap_or("agent");
            let task = str_field(object, &["label", "task"]).unwrap_or("");
            if task.is_empty() {
                format!("subtask {agent}")
            } else {
                format!("subtask {agent}: {}", first_line_compact(task, 50))
            }
        }
        _ => {
            let mut pairs = Vec::new();
            for (key, val) in object.iter().take(2) {
                let text = match val {
                    serde_json::Value::String(s) => first_line_compact(s, 36),
                    other => first_line_compact(&other.to_string(), 24),
                };
                pairs.push(format!("{key}={text}"));
            }
            if pairs.is_empty() {
                tool_name.to_owned()
            } else {
                format!("{tool_name} {}", pairs.join(" "))
            }
        }
    }
}

fn str_field<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    keys: &[&str],
) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| object.get(*key).and_then(serde_json::Value::as_str))
}

fn first_line_compact(text: &str, max_chars: usize) -> String {
    let single = text.lines().next().unwrap_or("").trim();
    if single.chars().count() <= max_chars {
        single.to_owned()
    } else {
        let prefix: String = single.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{prefix}…")
    }
}

fn status_glyph(status: ToolStatus, theme: &Theme, tick: u64) -> (&'static str, ratatui::style::Color) {
    match status {
        ToolStatus::Running => (
            glyphs::SPINNER_FRAMES[(tick as usize / 2) % glyphs::SPINNER_FRAMES.len()],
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

fn format_duration(duration_ms: u64) -> String {
    if duration_ms < 1000 {
        format!("{duration_ms}ms")
    } else {
        format!("{:.1}s", duration_ms as f64 / 1000.0)
    }
}

fn truncate(text: &str, width: usize) -> String {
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
