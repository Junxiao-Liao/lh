//! Predictable markdown degradation: prose wraps at the viewport width, code
//! fences are preserved verbatim, headings and lists stay readable. No syntax
//! highlighting — the transcript must read well at 80 columns without it.

use unicode_width::UnicodeWidthChar;

/// Greedy word wrap respecting display width (CJK and combining marks). A word
/// longer than the width is hard-broken.
pub fn wrap_line(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![String::new()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut current_width = 0;
    let mut last_space: Option<usize> = None;
    for character in text.chars() {
        if character == '\n' {
            lines.push(std::mem::take(&mut current));
            current_width = 0;
            last_space = None;
            continue;
        }
        let char_width = character.width().unwrap_or(0);
        if current_width + char_width > width && !current.is_empty() {
            if let Some(space) = last_space {
                let remainder = current[space + 1..].to_owned();
                current.truncate(space);
                lines.push(std::mem::take(&mut current));
                current = remainder;
                current_width = display_width(&current);
                last_space = current.rfind(' ');
            } else {
                lines.push(std::mem::take(&mut current));
                current_width = 0;
                last_space = None;
            }
        }
        if character == ' ' {
            last_space = Some(current.len());
        }
        current.push(character);
        current_width += char_width;
    }
    lines.push(current);
    lines
}

pub fn display_width(text: &str) -> usize {
    text.chars().map(|character| character.width().unwrap_or(0)).sum()
}

/// Degrades markdown to plain wrapped lines. Code fence content is kept
/// verbatim (wrapped only when overlong); other lines wrap as prose.
pub fn markdown_lines(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut in_fence = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            lines.extend(wrap_line(line, width));
            continue;
        }
        let prose = strip_heading(trimmed);
        if prose.is_empty() {
            lines.push(String::new());
        } else {
            lines.extend(wrap_line(prose, width));
        }
    }
    lines
}

fn strip_heading(line: &str) -> &str {
    let trimmed = line.trim_start_matches('#');
    if trimmed.len() < line.len() {
        trimmed.trim_start()
    } else {
        line
    }
}