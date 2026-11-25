//! Transcript rendering: each block becomes styled lines, cached by content
//! signature and width so completed blocks are not re-laid-out on every token.
//! Only the blocks intersecting the viewport are rendered.

use std::collections::HashMap;

use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    block::{Block, ToolStatus},
    markdown::{display_width, markdown_lines, wrap_line},
    strings::{BACKGROUND, FULL_OUTPUT, RUNNING},
};
use crate::theme::Theme;

#[derive(Default)]
pub struct RenderCache {
    entries: HashMap<String, Vec<Line<'static>>>,
}

impl RenderCache {
    pub fn new() -> Self {
        Self::default()
    }

    fn block_lines(&mut self, block: &Block, width: usize, theme: &Theme) -> Vec<Line<'static>> {
        let key = format!("{width}:{}", block.signature());
        if let Some(lines) = self.entries.get(&key) {
            return lines.clone();
        }
        let lines = render_block(block, width, theme);
        self.entries.insert(key, lines.clone());
        lines
    }
}

/// The visible transcript lines for a viewport, honoring the scroll offset.
pub fn render_viewport(
    transcript: &super::model::Transcript,
    width: usize,
    height: usize,
    theme: &Theme,
    cache: &mut RenderCache,
) -> Vec<Line<'static>> {
    let blocks = transcript.blocks();
    let rendered: Vec<Vec<Line<'static>>> = blocks
        .iter()
        .map(|block| cache.block_lines(block, width, theme))
        .collect();
    let total: usize = rendered.iter().map(Vec::len).sum();
    let offset = transcript.scroll_offset().min(total.saturating_sub(height));
    let end = total.saturating_sub(offset);
    let start = end.saturating_sub(height);

    let mut window = Vec::new();
    let mut cursor = 0;
    for lines in &rendered {
        let block_start = cursor;
        let block_end = cursor + lines.len();
        if block_end > start && block_start < end {
            let from = start.saturating_sub(block_start);
            let to = (end - block_start).min(lines.len());
            window.extend(lines[from..to].iter().cloned());
        }
        cursor = block_end;
        if cursor >= end {
            break;
        }
    }
    while window.len() < height {
        window.insert(0, Line::default());
    }
    window
}

pub fn total_lines(
    transcript: &super::model::Transcript,
    width: usize,
    theme: &Theme,
    cache: &mut RenderCache,
) -> usize {
    transcript
        .blocks()
        .iter()
        .map(|block| cache.block_lines(block, width, theme).len())
        .sum()
}

fn render_block(block: &Block, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    match block {
        Block::User { text } => {
            let mut lines = vec![Line::from(Span::styled(
                "> ",
                Style::default().fg(theme.accent).add_modifier(Modifier::BOLD),
            ))];
            for line in wrap_line(text, width.saturating_sub(2)) {
                lines.push(Line::from(Span::styled(
                    format!("  {line}"),
                    Style::default().fg(theme.text_strong),
                )));
            }
            lines.push(Line::default());
            lines
        }
        Block::Assistant { text } => {
            let mut lines: Vec<Line<'static>> = markdown_lines(text, width)
                .into_iter()
                .map(|line| Line::from(Span::styled(line, Style::default().fg(theme.text))))
                .collect();
            lines.push(Line::default());
            lines
        }
        Block::Streaming { thinking, text } => {
            let mut lines: Vec<Line<'static>> = Vec::new();
            if !thinking.is_empty() {
                for line in wrap_line(thinking, width) {
                    lines.push(Line::from(Span::styled(
                        line,
                        Style::default()
                            .fg(theme.text_muted)
                            .add_modifier(Modifier::ITALIC),
                    )));
                }
            }
            if !text.is_empty() {
                for line in markdown_lines(text, width) {
                    lines.push(Line::from(Span::styled(line, Style::default().fg(theme.text))));
                }
            }
            lines.push(Line::default());
            lines
        }
        Block::System { text } => wrap_line(text, width)
            .into_iter()
            .map(|line| {
                Line::from(Span::styled(
                    line,
                    Style::default().fg(theme.text_muted).add_modifier(Modifier::ITALIC),
                ))
            })
            .collect(),
        Block::Plan { entries } => render_plan(entries, width, theme),
        Block::Tool {
            tool_name,
            operation,
            status,
            duration_ms,
            output,
            output_file,
            live_tail,
            expanded,
            ..
        } => render_tool(
            tool_name,
            operation,
            *status,
            *duration_ms,
            output.as_deref(),
            output_file.as_deref(),
            live_tail.as_deref(),
            *expanded,
            width,
            theme,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn render_tool(
    tool_name: &str,
    operation: &str,
    status: ToolStatus,
    duration_ms: u64,
    output: Option<&str>,
    output_file: Option<&str>,
    live_tail: Option<&str>,
    expanded: bool,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let (glyph, color) = status_glyph(status, theme);
    let summary = tool_summary(tool_name, operation);
    let duration = format_duration(duration_ms);
    let label = if status == ToolStatus::Running {
        format!("{glyph} {summary} · {}", rust_i18n::t!(RUNNING))
    } else if status == ToolStatus::Background {
        format!("{glyph} {summary} · {}", rust_i18n::t!(BACKGROUND))
    } else {
        format!("{glyph} {summary} · {duration}")
    };
    let mut lines = vec![Line::from(Span::styled(
        truncate(&label, width),
        Style::default().fg(color),
    ))];

    if status == ToolStatus::Running {
        if let Some(tail) = live_tail {
            for line in tail.lines().rev().take(3).collect::<Vec<_>>().into_iter().rev() {
                lines.push(Line::from(Span::styled(
                    format!("  {}", truncate(line, width.saturating_sub(2))),
                    Style::default().fg(theme.text_faint),
                )));
            }
        }
        return lines;
    }

    if expanded {
        if let Some(output) = output {
            for line in output.lines() {
                lines.push(Line::from(Span::styled(
                    format!("  {}", truncate(line, width.saturating_sub(2))),
                    Style::default().fg(theme.text_muted),
                )));
            }
        }
        if let Some(path) = output_file {
            lines.push(Line::from(Span::styled(
                truncate(&format!("  {}", rust_i18n::t!(FULL_OUTPUT, path = path)), width),
                Style::default().fg(theme.text_faint),
            )));
        }
    }
    lines
}

fn render_plan(entries: &[lh_core::PlanEntry], width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(Span::styled(
        truncate(&crate::plans::header(entries), width),
        Style::default().fg(theme.text_strong).add_modifier(Modifier::BOLD),
    ))];
    for entry in entries {
        let style = Style::default().fg(crate::plans::status_color(entry.status, theme));
        for (position, wrapped) in wrap_line(&crate::plans::entry_line(entry), width.saturating_sub(2))
            .into_iter()
            .enumerate()
        {
            let prefix = if position == 0 { "  " } else { "    " };
            lines.push(Line::from(Span::styled(format!("{prefix}{wrapped}"), style)));
        }
    }
    lines.push(Line::default());
    lines
}

fn status_glyph(status: ToolStatus, theme: &Theme) -> (&'static str, ratatui::style::Color) {
    match status {
        ToolStatus::Running => ("⧖", theme.accent),
        ToolStatus::Background => ("⧖", theme.text_muted),
        ToolStatus::Completed => ("✓", theme.success),
        ToolStatus::Failed => ("✗", theme.error),
        ToolStatus::Rejected => ("⊘", theme.warning),
        ToolStatus::Interrupted => ("■", theme.warning),
        ToolStatus::Unknown => ("?", theme.text_muted),
    }
}

fn tool_summary(tool_name: &str, operation: &str) -> String {
    if tool_name == "bash"
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(operation)
            && let Some(command) = value.get("command").and_then(serde_json::Value::as_str) {
                return format!("bash {command}");
            }
    format!("{tool_name} {}", operation.chars().take(60).collect::<String>())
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