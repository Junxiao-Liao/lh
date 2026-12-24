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
    spec: &ToolRenderSpec<'_>,
    width: usize,
    theme: &Theme,
    tick: u64,
) -> Vec<RenderedLine> {
    let args = extract_tool_arguments(spec.tool_name, spec.operation);
    let header = compute_tool_header_lines(spec, &args, width, theme, tick);
    let mut lines = header.lines;
    if header.show_args_inline {
        push_wrapped_gutter_lines(&mut lines, &args.full_text, width, theme.text, theme);
    }
    if spec.status == ToolStatus::Running {
        if let Some(tail) = spec.live_tail {
            push_live_tail(
                &mut lines,
                tail,
                width,
                spec.brief_mode,
                header.show_args_inline,
                theme,
            );
        }
        return lines;
    }
    if !spec.brief_mode {
        push_tool_output(
            &mut lines,
            spec.output,
            spec.output_file,
            width,
            header.show_args_inline,
            theme,
        );
    }
    lines
}

struct ComputedToolHeader {
    lines: Vec<RenderedLine>,
    show_args_inline: bool,
}

fn compute_tool_header_lines(
    spec: &ToolRenderSpec<'_>,
    args: &extract::ToolArguments,
    width: usize,
    theme: &Theme,
    tick: u64,
) -> ComputedToolHeader {
    let (glyph, color) = status_glyph(spec.status, theme, tick);
    let duration = format_duration(spec.duration_ms);
    let line_count = spec.output.map_or(0, |text| text.lines().count());
    let masked_tag = if spec.masked {
        rust_i18n::t!(MASKED_TAG).to_string()
    } else {
        String::new()
    };
    let fold = if spec.brief_mode {
        glyphs::COLLAPSED
    } else {
        glyphs::EXPANDED
    };
    let available = width.max(1);
    let prefix_width = display_width(fold) + display_width(glyph) + 1;
    let fitted_tool_name = if spec.brief_mode {
        truncate(
            spec.tool_name,
            available.saturating_sub(prefix_width).max(1),
        )
    } else {
        spec.tool_name.to_owned()
    };
    let tool_width = display_width(&fitted_tool_name);
    let base_detail = tool_base_detail(
        spec.tool_name,
        spec.operation,
        spec.status,
        &duration,
        &masked_tag,
    );
    let base_detail_w = if base_detail.is_empty() {
        0
    } else {
        display_width(" · ") + display_width(&base_detail)
    };
    let base_budget = available.saturating_sub(prefix_width + tool_width + 1 + base_detail_w);
    let args_fit_header = !args.always_expandable
        && !args.full_text.contains('\n')
        && display_width(&args.brief_single_line) <= base_budget;
    let detail = tool_detail_label(
        spec,
        args_fit_header,
        line_count,
        &base_detail,
        &duration,
        &masked_tag,
    );
    let detail_text = if detail.is_empty() {
        String::new()
    } else {
        format!(" · {detail}")
    };
    let show_args_inline =
        !spec.brief_mode && !args_fit_header && !args.full_text.trim().is_empty();
    let header_source = if show_args_inline || args.brief_single_line.is_empty() {
        spec.tool_name.to_owned()
    } else {
        format!("{} {}", spec.tool_name, args.brief_single_line)
    };
    let args_budget =
        available.saturating_sub(prefix_width + tool_width + 1 + display_width(&detail_text));
    let lines = render_tool_header(
        &ToolHeaderSpec {
            fold,
            glyph,
            color,
            fitted_tool_name: &fitted_tool_name,
            header_source: &header_source,
            brief_args: &args.brief_single_line,
            detail_text: &detail_text,
            prefix_width,
            tool_width,
            available,
            args_budget,
            args_fit_header,
            show_args_inline,
            brief_mode: spec.brief_mode,
        },
        theme,
    );
    ComputedToolHeader {
        lines,
        show_args_inline,
    }
}

struct ToolHeaderSpec<'a> {
    fold: &'a str,
    glyph: &'a str,
    color: ratatui::style::Color,
    fitted_tool_name: &'a str,
    header_source: &'a str,
    brief_args: &'a str,
    detail_text: &'a str,
    prefix_width: usize,
    tool_width: usize,
    available: usize,
    args_budget: usize,
    args_fit_header: bool,
    show_args_inline: bool,
    brief_mode: bool,
}

fn tool_base_detail(
    tool_name: &str,
    operation: &str,
    status: ToolStatus,
    duration: &str,
    masked_tag: &str,
) -> String {
    let backgroundable = status == ToolStatus::Running && backgroundable_tool(tool_name, operation);
    match status {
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
    }
}

fn tool_detail_label(
    spec: &ToolRenderSpec<'_>,
    args_fit_header: bool,
    line_count: usize,
    base_detail: &str,
    duration: &str,
    masked_tag: &str,
) -> String {
    if !spec.brief_mode {
        return base_detail.to_owned();
    }
    match spec.status {
        ToolStatus::Running | ToolStatus::Background if !args_fit_header => {
            rust_i18n::t!(DETAIL_RUNNING_FULL, detail = base_detail).to_string()
        }
        ToolStatus::Running | ToolStatus::Background => base_detail.to_owned(),
        _ if line_count > 0 => rust_i18n::t!(
            DETAIL_LINES_FULL,
            duration = duration,
            count = line_count.to_string(),
            masked = masked_tag
        )
        .to_string(),
        _ if !args_fit_header => rust_i18n::t!(
            DETAIL_DURATION_FULL,
            duration = duration,
            masked = masked_tag
        )
        .to_string(),
        _ => base_detail.to_owned(),
    }
}

fn render_tool_header(spec: &ToolHeaderSpec<'_>, theme: &Theme) -> Vec<RenderedLine> {
    if spec.brief_mode {
        let mut header_spans = vec![
            Span::styled(spec.fold.to_owned(), Style::default().fg(theme.text_faint)),
            Span::styled(
                format!("{} ", spec.glyph),
                Style::default().fg(spec.color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                spec.fitted_tool_name.to_owned(),
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD),
            ),
        ];
        if !spec.show_args_inline && !spec.brief_args.is_empty() && spec.args_budget > 0 {
            let rendered_args = if spec.args_fit_header {
                truncate(spec.brief_args, spec.args_budget)
            } else {
                truncate_with_ellipsis(spec.brief_args, spec.args_budget)
            };
            header_spans.push(Span::raw(" "));
            header_spans.push(Span::styled(
                rendered_args,
                Style::default().fg(theme.text_muted),
            ));
        }
        if !spec.detail_text.is_empty() {
            let remaining = spec
                .available
                .saturating_sub(spec.prefix_width + spec.tool_width)
                .max(1);
            header_spans.push(Span::styled(
                truncate(spec.detail_text, remaining),
                Style::default().fg(theme.text_faint),
            ));
        }
        return vec![RenderedLine::plain(
            Line::from(header_spans),
            spec.header_source.to_owned(),
            spec.prefix_width,
            None,
        )];
    }
    let mut body_spans = vec![Span::styled(
        spec.fitted_tool_name.to_owned(),
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::BOLD),
    )];
    if !spec.show_args_inline && !spec.brief_args.is_empty() {
        body_spans.push(Span::raw(" "));
        body_spans.push(Span::styled(
            spec.brief_args.to_owned(),
            Style::default().fg(theme.text_muted),
        ));
    }
    if !spec.detail_text.is_empty() {
        body_spans.push(Span::styled(
            spec.detail_text.to_owned(),
            Style::default().fg(theme.text_faint),
        ));
    }
    let body_width = spec.available.saturating_sub(spec.prefix_width).max(1);
    let cont_prefix = " ".repeat(spec.prefix_width);
    wrap_spans(&body_spans, body_width)
        .into_iter()
        .enumerate()
        .map(|(index, segment_spans)| {
            let mut row_spans = if index == 0 {
                vec![
                    Span::styled(spec.fold.to_owned(), Style::default().fg(theme.text_faint)),
                    Span::styled(
                        format!("{} ", spec.glyph),
                        Style::default().fg(spec.color).add_modifier(Modifier::BOLD),
                    ),
                ]
            } else {
                vec![Span::raw(cont_prefix.clone())]
            };
            row_spans.extend(segment_spans);
            let (source, join) = if index == 0 {
                (spec.header_source.to_owned(), None)
            } else {
                (String::new(), Some(""))
            };
            RenderedLine::plain(Line::from(row_spans), source, spec.prefix_width, join)
        })
        .collect()
}

fn push_wrapped_gutter_lines(
    lines: &mut Vec<RenderedLine>,
    text: &str,
    width: usize,
    color: ratatui::style::Color,
    theme: &Theme,
) {
    let body_width = width.saturating_sub(2).max(1);
    for (segment, join) in wrap_with_joins(text, body_width) {
        lines.push(RenderedLine::plain(
            Line::from(vec![
                Span::styled(CONTENT_GUTTER, Style::default().fg(theme.text_faint)),
                Span::styled(segment.clone(), Style::default().fg(color)),
            ]),
            segment,
            2,
            join,
        ));
    }
}

fn push_live_tail(
    lines: &mut Vec<RenderedLine>,
    tail: &str,
    width: usize,
    brief_mode: bool,
    show_args_inline: bool,
    theme: &Theme,
) {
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
            push_wrapped_gutter_lines(lines, line, width, theme.text_faint, theme);
        }
    }
}

fn push_tool_output(
    lines: &mut Vec<RenderedLine>,
    output: Option<&str>,
    output_file: Option<&str>,
    width: usize,
    show_args_inline: bool,
    theme: &Theme,
) {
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
                push_wrapped_gutter_lines(lines, raw, width, theme.text_muted, theme);
            }
        }
    }
    if let Some(path) = output_file {
        let notice = rust_i18n::t!(FULL_OUTPUT, path = path).to_string();
        for (index, (segment, join)) in wrap_with_joins(&notice, body_width).into_iter().enumerate()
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
