mod extract;
mod format;
mod outcome;

use lh_core::api::session::ToolOutcome;
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

pub use self::outcome::finished_outcome_glyph;
pub(super) use self::outcome::{line_count_label, outcome_label};
use self::{
    extract::extract_tool_arguments,
    format::{first_line_compact, truncate, truncate_with_ellipsis},
    outcome::{brief_result_lines, header_details, last_lines, outcome_glyph},
};
use crate::{
    diff,
    theme::Theme,
    transcript::{
        markdown::{display_width, wrap_with_joins},
        rendered_line::RenderedLine,
        strings::FULL_OUTPUT,
    },
    ui::{
        glyphs::{self, CONTENT_GUTTER, EMPTY_GUTTER},
        text::{spans_display_width, wrap_line, wrap_spans},
    },
};

const BRIEF_ROWS_PER_LINE: usize = 3;
const RUNNING_TAIL_BRIEF: usize = 3;

pub(super) struct ToolRenderSpec<'a> {
    pub tool_name: &'a str,
    pub operation: &'a str,
    pub outcome: Option<ToolOutcome>,
    pub duration_ms: Option<u64>,
    pub output: Option<&'a str>,
    pub output_file: Option<&'a str>,
    pub live_tail: Option<&'a str>,
    pub masked: bool,
    pub brief_mode: bool,
}

pub fn backgroundable_tool(tool_name: &str, _operation: &str) -> bool {
    matches!(tool_name, "bash" | "subagent")
}

pub fn summarize_tool(tool_name: &str, operation: &str) -> String {
    let arguments = extract_tool_arguments(tool_name, operation).brief_single_line;
    if arguments.is_empty() || arguments == tool_name {
        return tool_name.to_owned();
    }
    format!("{tool_name} {}", first_line_compact(&arguments, 80))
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
    let running = spec.outcome.is_none();
    if spec.brief_mode {
        if running {
            let tail = spec.live_tail.unwrap_or_default().lines();
            let shown = last_lines(&tail.collect::<Vec<_>>(), RUNNING_TAIL_BRIEF);
            push_brief_lines(&mut lines, &shown, 1, width, theme);
        } else {
            let shown = brief_result_lines(spec);
            push_brief_lines(&mut lines, &shown, BRIEF_ROWS_PER_LINE, width, theme);
        }
    } else if running {
        push_tool_output(
            &mut lines,
            spec.live_tail,
            None,
            width,
            header.show_args_inline,
            theme,
        );
    } else {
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
    let (glyph, color) = outcome_glyph(spec.outcome, theme, tick);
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
    let detail = header_details(spec);
    let detail_text = if detail.is_empty() {
        String::new()
    } else {
        format!(" · {detail}")
    };
    let args_budget =
        available.saturating_sub(prefix_width + tool_width + 1 + display_width(&detail_text));
    let brief_fits = display_width(&args.brief_single_line) <= args_budget;
    let show_args_inline = !spec.brief_mode
        && !args.full_text.is_empty()
        && !(brief_fits && args.full_text == args.brief_single_line);
    let header_source = if show_args_inline || args.brief_single_line.is_empty() {
        spec.tool_name.to_owned()
    } else {
        format!("{} {}", spec.tool_name, args.brief_single_line)
    };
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
            brief_is_complete: brief_fits && !args.brief_is_cut,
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
    brief_is_complete: bool,
    show_args_inline: bool,
    brief_mode: bool,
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
            let rendered_args = if spec.brief_is_complete {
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
    let body_width = spec.available.saturating_sub(spec.prefix_width).max(1);
    let cont_prefix = " ".repeat(spec.prefix_width);
    let mut lines = wrap_spans(&body_spans, body_width);
    if !spec.detail_text.is_empty() {
        let detail = spec
            .detail_text
            .strip_prefix(" · ")
            .unwrap_or(spec.detail_text);
        append_metadata_lines(
            &mut lines,
            detail,
            body_width,
            Style::default().fg(theme.text_faint),
        );
    }
    lines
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

fn append_metadata_lines(
    lines: &mut Vec<Vec<Span<'static>>>,
    detail: &str,
    width: usize,
    style: Style,
) {
    const SEP: &str = " · ";
    let sep_width = display_width(SEP);
    for part in detail.split(SEP).filter(|part| !part.is_empty()) {
        let part_width = display_width(part);
        let fits_last = lines.last().is_some_and(|last| {
            !last.is_empty() && spans_display_width(last) + sep_width + part_width <= width
        });
        if fits_last && let Some(last) = lines.last_mut() {
            last.push(Span::styled(SEP, style));
            last.push(Span::styled(part.to_owned(), style));
            continue;
        }
        for wrapped in wrap_line(part, width) {
            lines.push(vec![Span::styled(wrapped, style)]);
        }
    }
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

fn push_brief_lines(
    lines: &mut Vec<RenderedLine>,
    shown: &[&str],
    rows_per_line: usize,
    width: usize,
    theme: &Theme,
) {
    let body_width = width.saturating_sub(2).max(1);
    for line in shown {
        let line = truncate(line, body_width * rows_per_line);
        push_wrapped_gutter_lines(lines, &line, width, theme.text_muted, theme);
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
