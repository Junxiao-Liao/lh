use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    block::ToolStatus,
    markdown::{display_width, wrap_with_joins},
    rendered_line::RenderedLine,
    strings::{
        ASK_QUESTIONS, BACKGROUND, DETAIL_DURATION_FULL, DETAIL_LINES_FULL, DETAIL_RUNNING_FULL,
        FULL_OUTPUT, MASKED_TAG, PLAN_ITEMS, RUNNING, RUNNING_BG_HINT,
    },
};
use crate::{
    diff,
    theme::Theme,
    ui::{
        glyphs::{self, CONTENT_GUTTER, EMPTY_GUTTER},
        text::wrap_spans,
    },
};

const RUNNING_TAIL_BRIEF: usize = 3;

struct ToolArguments {
    brief_single_line: String,
    full_text: String,
    always_expandable: bool,
}

pub fn backgroundable_tool(tool_name: &str, _operation: &str) -> bool {
    matches!(tool_name, "bash" | "subagent")
}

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
    let args = extract_tool_arguments(tool_name, operation);
    let duration = format_duration(duration_ms);
    let line_count = output.map(|text| text.lines().count()).unwrap_or(0);
    let masked_tag = if masked {
        rust_i18n::t!(MASKED_TAG).to_string()
    } else {
        String::new()
    };
    let fold = if brief_mode {
        glyphs::COLLAPSED
    } else {
        glyphs::EXPANDED
    };
    let available = width.max(1);
    let prefix_width = display_width(fold) + display_width(glyph) + 1;
    let fitted_tool_name = if brief_mode {
        truncate(tool_name, available.saturating_sub(prefix_width).max(1))
    } else {
        tool_name.to_owned()
    };
    let tool_width = display_width(&fitted_tool_name);

    let backgroundable = status == ToolStatus::Running && backgroundable_tool(tool_name, operation);
    let base_detail = match status {
        ToolStatus::Running if backgroundable => {
            format!(
                "{} · {}",
                rust_i18n::t!(RUNNING),
                rust_i18n::t!(RUNNING_BG_HINT)
            )
        }
        ToolStatus::Running => rust_i18n::t!(RUNNING).to_string(),
        ToolStatus::Background => rust_i18n::t!(BACKGROUND).to_string(),
        _ => format!("{duration}{masked_tag}"),
    };
    let base_detail_width = if base_detail.is_empty() {
        0
    } else {
        display_width(" · ") + display_width(&base_detail)
    };
    let base_args_budget =
        available.saturating_sub(prefix_width + tool_width + 1 + base_detail_width);
    let args_fit_header = !args.always_expandable
        && !args.full_text.contains('\n')
        && display_width(&args.brief_single_line) <= base_args_budget;

    let detail = if brief_mode {
        match status {
            ToolStatus::Running | ToolStatus::Background if !args_fit_header => {
                rust_i18n::t!(DETAIL_RUNNING_FULL, detail = base_detail.as_str()).to_string()
            }
            ToolStatus::Running | ToolStatus::Background => base_detail,
            _ if line_count > 0 => rust_i18n::t!(
                DETAIL_LINES_FULL,
                duration = duration.as_str(),
                count = line_count.to_string(),
                masked = masked_tag.as_str()
            )
            .to_string(),
            _ if !args_fit_header => rust_i18n::t!(
                DETAIL_DURATION_FULL,
                duration = duration.as_str(),
                masked = masked_tag.as_str()
            )
            .to_string(),
            _ => base_detail,
        }
    } else {
        base_detail
    };
    let detail_text = if detail.is_empty() {
        String::new()
    } else {
        format!(" · {detail}")
    };
    let detail_width = display_width(&detail_text);
    let args_budget = available.saturating_sub(prefix_width + tool_width + 1 + detail_width);
    let show_args_inline = !brief_mode && !args_fit_header && !args.full_text.trim().is_empty();

    let header_source = if show_args_inline || args.brief_single_line.is_empty() {
        tool_name.to_owned()
    } else {
        format!("{tool_name} {}", args.brief_single_line)
    };
    let mut lines = if brief_mode {
        let mut header_spans = vec![
            Span::styled(fold, Style::default().fg(theme.text_faint)),
            Span::styled(
                format!("{glyph} "),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                fitted_tool_name,
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD),
            ),
        ];
        if !show_args_inline && !args.brief_single_line.is_empty() && args_budget > 0 {
            let rendered_args = if !args_fit_header {
                truncate_with_ellipsis(&args.brief_single_line, args_budget)
            } else {
                truncate(&args.brief_single_line, args_budget)
            };
            header_spans.push(Span::raw(" "));
            header_spans.push(Span::styled(
                rendered_args,
                Style::default().fg(theme.text_muted),
            ));
        }
        if !detail_text.is_empty() {
            let remaining = available.saturating_sub(prefix_width + tool_width).max(1);
            header_spans.push(Span::styled(
                truncate(&detail_text, remaining),
                Style::default().fg(theme.text_faint),
            ));
        }
        vec![RenderedLine::plain(
            Line::from(header_spans),
            header_source,
            prefix_width,
            None,
        )]
    } else {
        let mut body_spans = vec![Span::styled(
            fitted_tool_name,
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        )];
        if !show_args_inline && !args.brief_single_line.is_empty() {
            body_spans.push(Span::raw(" "));
            body_spans.push(Span::styled(
                args.brief_single_line.clone(),
                Style::default().fg(theme.text_muted),
            ));
        }
        if !detail_text.is_empty() {
            body_spans.push(Span::styled(
                detail_text,
                Style::default().fg(theme.text_faint),
            ));
        }
        let body_width = available.saturating_sub(prefix_width).max(1);
        let cont_prefix = " ".repeat(prefix_width);
        wrap_spans(&body_spans, body_width)
            .into_iter()
            .enumerate()
            .map(|(index, segment_spans)| {
                let mut row_spans = if index == 0 {
                    vec![
                        Span::styled(fold, Style::default().fg(theme.text_faint)),
                        Span::styled(
                            format!("{glyph} "),
                            Style::default().fg(color).add_modifier(Modifier::BOLD),
                        ),
                    ]
                } else {
                    vec![Span::raw(cont_prefix.clone())]
                };
                row_spans.extend(segment_spans);
                let (source, join) = if index == 0 {
                    (header_source.clone(), None)
                } else {
                    (String::new(), Some(""))
                };
                RenderedLine::plain(Line::from(row_spans), source, prefix_width, join)
            })
            .collect()
    };

    if show_args_inline {
        let body_width = width.saturating_sub(2).max(1);
        for (segment, join) in wrap_with_joins(&args.full_text, body_width) {
            lines.push(RenderedLine::plain(
                Line::from(vec![
                    Span::styled(CONTENT_GUTTER, Style::default().fg(theme.text_faint)),
                    Span::styled(segment.clone(), Style::default().fg(theme.text)),
                ]),
                segment,
                2,
                join,
            ));
        }
    }

    if status == ToolStatus::Running {
        if let Some(tail) = live_tail {
            let tail_lines: Vec<&str> = if brief_mode {
                tail.lines()
                    .rev()
                    .take(RUNNING_TAIL_BRIEF)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect()
            } else {
                tail.lines().collect()
            };
            if show_args_inline && !tail_lines.is_empty() {
                lines.push(gutter_separator(theme));
            }
            let body_width = width.saturating_sub(2).max(1);
            for line in tail_lines {
                if brief_mode {
                    lines.push(RenderedLine::plain(
                        Line::from(vec![
                            Span::styled(CONTENT_GUTTER, Style::default().fg(theme.text_faint)),
                            Span::styled(
                                truncate(line, body_width),
                                Style::default().fg(theme.text_faint),
                            ),
                        ]),
                        line.to_owned(),
                        2,
                        None,
                    ));
                } else {
                    for (segment, join) in wrap_with_joins(line, body_width) {
                        lines.push(RenderedLine::plain(
                            Line::from(vec![
                                Span::styled(CONTENT_GUTTER, Style::default().fg(theme.text_faint)),
                                Span::styled(
                                    segment.clone(),
                                    Style::default().fg(theme.text_faint),
                                ),
                            ]),
                            segment,
                            2,
                            join,
                        ));
                    }
                }
            }
        }
        return lines;
    }

    if !brief_mode {
        let has_output = output.is_some_and(|text| !text.is_empty());
        if show_args_inline && has_output {
            lines.push(gutter_separator(theme));
        }
        let body_width = width.saturating_sub(2).max(1);
        if let Some(output_text) = output {
            if diff::is_unified_diff(output_text) {
                let parsed = diff::parse(output_text);
                let rendered_diff = diff::render(&parsed, body_width.max(12), theme);
                let raw_lines: Vec<&str> = output_text.lines().collect();
                for (index, diff_line) in rendered_diff.into_iter().enumerate() {
                    let mut spans = vec![Span::styled(
                        CONTENT_GUTTER,
                        Style::default().fg(theme.text_faint),
                    )];
                    spans.extend(diff_line.spans);
                    let src = raw_lines.get(index).copied().unwrap_or("").to_owned();
                    lines.push(RenderedLine::plain(Line::from(spans), src, 2, None));
                }
            } else {
                for raw in output_text.lines() {
                    for (segment, join) in wrap_with_joins(raw, body_width) {
                        lines.push(RenderedLine::plain(
                            Line::from(vec![
                                Span::styled(CONTENT_GUTTER, Style::default().fg(theme.text_faint)),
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
            }
        }
        if let Some(path) = output_file {
            let notice = rust_i18n::t!(FULL_OUTPUT, path = path).to_string();
            for (index, (segment, join)) in
                wrap_with_joins(&notice, body_width).into_iter().enumerate()
            {
                let source = if index == 0 {
                    path.to_owned()
                } else {
                    String::new()
                };
                let join = if index == 0 { None } else { join.or(Some("")) };
                lines.push(RenderedLine::plain(
                    Line::from(vec![
                        Span::raw(EMPTY_GUTTER),
                        Span::styled(segment, Style::default().fg(theme.text_faint)),
                    ]),
                    source,
                    2,
                    join,
                ));
            }
        }
    }
    lines
}

fn gutter_separator(theme: &Theme) -> RenderedLine {
    RenderedLine::plain(
        Line::from(Span::styled(
            CONTENT_GUTTER,
            Style::default().fg(theme.text_faint),
        )),
        String::new(),
        2,
        None,
    )
}

fn extract_tool_arguments(tool_name: &str, operation: &str) -> ToolArguments {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(operation) else {
        let trimmed = operation.trim();
        return ToolArguments {
            brief_single_line: first_line_trimmed(trimmed),
            full_text: trimmed.to_owned(),
            always_expandable: trimmed.contains('\n'),
        };
    };
    let Some(object) = value.as_object() else {
        let trimmed = operation.trim();
        return ToolArguments {
            brief_single_line: first_line_trimmed(trimmed),
            full_text: trimmed.to_owned(),
            always_expandable: trimmed.contains('\n'),
        };
    };
    match tool_name {
        "bash" => {
            if let Some(cmd) = object.get("command").and_then(serde_json::Value::as_str) {
                ToolArguments {
                    brief_single_line: first_line_trimmed(cmd),
                    full_text: cmd.to_owned(),
                    always_expandable: cmd.lines().count() > 1,
                }
            } else if str_field(object, &["action"]) == Some("query") {
                let text = format!("query {}", str_field(object, &["task_id"]).unwrap_or("?"));
                ToolArguments {
                    brief_single_line: text.clone(),
                    full_text: text,
                    always_expandable: false,
                }
            } else {
                ToolArguments {
                    brief_single_line: String::new(),
                    full_text: String::new(),
                    always_expandable: false,
                }
            }
        }
        "read" => {
            let path = str_field(object, &["path", "file_path"]).unwrap_or("?");
            let offset = object.get("offset").and_then(serde_json::Value::as_u64);
            let limit = object.get("limit").and_then(serde_json::Value::as_u64);
            let text = match (offset, limit) {
                (Some(start), Some(count)) => format!("{path}:{start}-{}", start + count),
                (Some(start), None) => format!("{path}:{start}+"),
                _ => path.to_owned(),
            };
            ToolArguments {
                brief_single_line: first_line_trimmed(&text),
                full_text: text,
                always_expandable: false,
            }
        }
        "edit" | "write" => {
            let path = str_field(object, &["path", "file_path"])
                .unwrap_or("?")
                .to_owned();
            ToolArguments {
                brief_single_line: first_line_trimmed(&path),
                full_text: path,
                always_expandable: false,
            }
        }
        "web_search" => {
            let query = str_field(object, &["query", "q"]).unwrap_or("?");
            let text = format!("\"{query}\"");
            ToolArguments {
                brief_single_line: first_line_trimmed(&text),
                full_text: text,
                always_expandable: query.contains('\n'),
            }
        }
        "web_fetch" => {
            let url = str_field(object, &["url"]).unwrap_or("?").to_owned();
            ToolArguments {
                brief_single_line: first_line_trimmed(&url),
                full_text: url,
                always_expandable: false,
            }
        }
        "memory" => {
            let action = str_field(object, &["action", "op", "operation"]).unwrap_or("update");
            let path = str_field(object, &["path", "name", "title"]).unwrap_or("");
            let text = if path.is_empty() {
                action.to_owned()
            } else {
                format!("{action} {path}")
            };
            ToolArguments {
                brief_single_line: first_line_trimmed(&text),
                full_text: text,
                always_expandable: false,
            }
        }
        "plan" => {
            let text = object
                .get("entries")
                .and_then(serde_json::Value::as_array)
                .map(|entries| {
                    rust_i18n::t!(PLAN_ITEMS, count = entries.len().to_string()).to_string()
                })
                .unwrap_or_default();
            ToolArguments {
                brief_single_line: text.clone(),
                full_text: text,
                always_expandable: false,
            }
        }
        "ask" => {
            if let Some(items) = object
                .get("questions")
                .and_then(serde_json::Value::as_array)
            {
                let questions: Vec<&str> = items
                    .iter()
                    .filter_map(|item| {
                        item.as_object()
                            .and_then(|obj| str_field(obj, &["question"]))
                    })
                    .collect();
                if items.len() > 1 {
                    let full_text = questions
                        .iter()
                        .enumerate()
                        .map(|(index, question)| format!("{}. {question}", index + 1))
                        .collect::<Vec<_>>()
                        .join("\n");
                    ToolArguments {
                        brief_single_line: rust_i18n::t!(
                            ASK_QUESTIONS,
                            count = items.len().to_string()
                        )
                        .to_string(),
                        full_text,
                        always_expandable: !questions.is_empty(),
                    }
                } else {
                    let first = questions.first().copied().unwrap_or("");
                    ToolArguments {
                        brief_single_line: first_line_trimmed(first),
                        full_text: first.to_owned(),
                        always_expandable: first.contains('\n'),
                    }
                }
            } else {
                let question = str_field(object, &["question"]).unwrap_or("");
                ToolArguments {
                    brief_single_line: first_line_trimmed(question),
                    full_text: question.to_owned(),
                    always_expandable: question.contains('\n'),
                }
            }
        }
        "subtask" => {
            let agent = str_field(object, &["agent"]).unwrap_or("agent");
            let label = str_field(object, &["label"]);
            let task = str_field(object, &["task"]);
            let brief_detail = label.or(task).unwrap_or("");
            let brief_single_line = if brief_detail.is_empty() {
                agent.to_owned()
            } else {
                format!("{agent}: {}", first_line_trimmed(brief_detail))
            };
            let full_text = match (label, task) {
                (Some(label), Some(task)) if label != task => {
                    format!("{agent}: {label}\n{task}")
                }
                (_, Some(task)) => format!("{agent}: {task}"),
                (Some(label), None) => format!("{agent}: {label}"),
                (None, None) => agent.to_owned(),
            };
            let always_expandable = full_text.contains('\n') || full_text != brief_single_line;
            ToolArguments {
                brief_single_line,
                full_text,
                always_expandable,
            }
        }
        _ => {
            let mut brief_pairs = Vec::new();
            let mut full_pairs = Vec::new();
            let mut any_multiline = false;
            for (key, val) in object.iter() {
                let raw = match val {
                    serde_json::Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
                if raw.contains('\n') {
                    any_multiline = true;
                }
                brief_pairs.push(format!("{key}={}", first_line_trimmed(&raw)));
                full_pairs.push(format!("{key}={raw}"));
            }
            let brief_single_line = brief_pairs.join(" ");
            let full_text = if any_multiline || full_pairs.len() > 2 {
                full_pairs.join("\n")
            } else {
                full_pairs.join(" ")
            };
            let always_expandable = any_multiline || full_text != brief_single_line;
            ToolArguments {
                brief_single_line,
                full_text,
                always_expandable,
            }
        }
    }
}

fn first_line_trimmed(text: &str) -> String {
    text.lines().next().unwrap_or("").trim().to_owned()
}

fn truncate_with_ellipsis(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if display_width(text) < width {
        return format!("{text}…");
    }
    truncate(text, width)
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
                Some(n) => format!("plan {}", rust_i18n::t!(PLAN_ITEMS, count = n.to_string())),
                None => "plan".to_owned(),
            }
        }
        "ask" => {
            if let Some(items) = object
                .get("questions")
                .and_then(serde_json::Value::as_array)
            {
                let first = items
                    .first()
                    .and_then(serde_json::Value::as_object)
                    .and_then(|item| str_field(item, &["question"]))
                    .unwrap_or("");
                if items.len() > 1 {
                    format!(
                        "ask {}",
                        rust_i18n::t!(ASK_QUESTIONS, count = items.len().to_string())
                    )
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

fn status_glyph(
    status: ToolStatus,
    theme: &Theme,
    tick: u64,
) -> (&'static str, ratatui::style::Color) {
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
