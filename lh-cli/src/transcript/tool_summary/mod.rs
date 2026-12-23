mod extract;
mod format;
mod summarize;

use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

pub use self::summarize::summarize_tool;
use self::{
    extract::extract_tool_arguments,
    format::{format_duration, status_glyph, truncate, truncate_with_ellipsis},
};
use crate::{
    diff,
    theme::Theme,
    transcript::{
        block::ToolStatus,
        markdown::{display_width, wrap_with_joins},
        rendered_line::RenderedLine,
        strings::{
            BACKGROUND, DETAIL_DURATION_FULL, DETAIL_LINES_FULL, DETAIL_RUNNING_FULL, FULL_OUTPUT,
            MASKED_TAG, RUNNING, RUNNING_BG_HINT,
        },
    },
    ui::{
        glyphs::{self, CONTENT_GUTTER, EMPTY_GUTTER},
        text::wrap_spans,
    },
};

const RUNNING_TAIL_BRIEF: usize = 3;

pub(super) struct ToolRenderSpec<'a> {
    pub tool_name: &'a str,
    pub operation: &'a str,
    pub status: ToolStatus,
    pub duration_ms: u64,
    pub output: Option<&'a str>,
    pub output_file: Option<&'a str>,
    pub live_tail: Option<&'a str>,
    pub masked: bool,
    pub brief_mode: bool,
}

pub fn backgroundable_tool(tool_name: &str, _operation: &str) -> bool {
    matches!(tool_name, "bash" | "subagent")
}

pub(super) fn render_tool(
    spec: ToolRenderSpec<'_>,
    width: usize,
    theme: &Theme,
    tick: u64,
) -> Vec<RenderedLine> {
    let ToolRenderSpec {
        tool_name,
        operation,
        status,
        duration_ms,
        output,
        output_file,
        live_tail,
        masked,
        brief_mode,
    } = spec;
    let (glyph, color) = status_glyph(status, theme, tick);
    let args = extract_tool_arguments(tool_name, operation);
    let duration = format_duration(duration_ms);
    let line_count = output.map_or(0, |text| text.lines().count());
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
