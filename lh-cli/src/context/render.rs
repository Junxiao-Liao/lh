use lh_core::api::session::{ContextReport, ContextSectionKind, UsageTotals};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::strings;
use crate::{
    theme::Theme,
    ui::{PanelTone, box_lines, display_width, glyphs::SKIP, wrap_line},
};

pub fn action_hints() -> Vec<(String, String)> {
    vec![
        ("↑↓".to_owned(), t!("context.hint_scroll").to_string()),
        ("esc".to_owned(), t!("context.hint_close").to_string()),
    ]
}

pub fn render(report: &ContextReport, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    render_with_totals(report, None, width, theme)
}

pub fn render_with_totals(
    report: &ContextReport,
    totals: Option<&UsageTotals>,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let width = width.max(1);
    let section_labels: Vec<String> = report
        .sections
        .iter()
        .map(|section| section_label(section.kind))
        .collect();
    let usage_labels = [
        t!("context.usage_requests"),
        t!("context.usage_input"),
        t!("context.usage_output"),
        t!("context.usage_cache"),
    ];
    let label_width = section_labels
        .iter()
        .map(|label| label.len())
        .chain(usage_labels.iter().map(|label| label.len()))
        .chain(
            [
                t!("context.label_baseline"),
                t!("context.label_estimated"),
                t!("context.label_window"),
            ]
            .iter()
            .map(|label| label.len()),
        )
        .max()
        .unwrap_or(14)
        .saturating_add(2)
        .min(22);

    let denom = report
        .window
        .filter(|&w| w > 0)
        .unwrap_or_else(|| report.total_estimated.max(1));
    let mut lines = render_breakdown_box(report, &section_labels, denom, label_width, width, theme);
    lines.push(Line::default());
    lines.extend(render_summary_box(report, label_width, width, theme));
    if let Some(totals) = totals {
        lines.push(Line::default());
        lines.extend(render_usage_box(totals, label_width, width, theme));
    }
    lines
}

fn render_breakdown_box(
    report: &ContextReport,
    section_labels: &[String],
    denom: u64,
    label_width: usize,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let inner_width = width.saturating_sub(4).max(1);
    let mut breakdown = Vec::new();
    let mut absent = Vec::new();
    for (section, label) in report.sections.iter().zip(section_labels.iter()) {
        if section.present {
            let value = t!(
                "context.tokens_compact",
                tokens = format_tokens(section.estimated_tokens)
            )
            .to_string();
            breakdown.extend(measure_rows(
                &MeasureRowSpec {
                    label,
                    value: &value,
                    part: section.estimated_tokens,
                    total: denom,
                    label_width,
                    width: inner_width,
                },
                theme,
            ));
        } else {
            absent.push(label.clone());
        }
    }
    if !absent.is_empty() {
        let text = format!("{}: {}", t!(strings::SECTION_ABSENT), absent.join(", "));
        for segment in crate::transcript::wrap_line(&text, inner_width.saturating_sub(2).max(1)) {
            breakdown.push(Line::from(vec![
                Span::raw("  "),
                Span::styled(segment, Style::default().fg(theme.text_muted)),
            ]));
        }
    }
    box_lines(
        Some(t!("context.breakdown_title").as_ref()),
        None,
        breakdown,
        width,
        false,
        PanelTone::Default,
        theme,
    )
}

fn render_summary_box(
    report: &ContextReport,
    label_width: usize,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let inner_width = width.saturating_sub(4).max(1);
    let mut summary = Vec::new();
    let baseline_label = t!("context.label_baseline").to_string();
    let estimated_label = t!("context.label_estimated").to_string();
    let window_label = t!("context.label_window").to_string();
    let (est_label, est_value) = match &report.baseline {
        Some(baseline) => (
            baseline_label.as_str(),
            t!(
                "context.baseline",
                reported =
                    format_tokens(baseline.reported.total_input() + baseline.reported.output),
                trailing = format_tokens(baseline.trailing_estimate)
            )
            .to_string(),
        ),
        None => (
            estimated_label.as_str(),
            t!(
                "context.estimated",
                tokens = format_tokens(report.total_estimated)
            )
            .to_string(),
        ),
    };
    summary.extend(text_rows(
        est_label,
        &est_value,
        false,
        label_width,
        inner_width,
        theme,
    ));
    match (report.window, report.free_space) {
        (Some(window), Some(free)) => {
            let window_value = t!(
                "context.window",
                window = format_tokens(window),
                free = format_tokens(free)
            )
            .to_string();
            summary.extend(measure_rows(
                &MeasureRowSpec {
                    label: &window_label,
                    value: &window_value,
                    part: report.total_estimated,
                    total: window,
                    label_width,
                    width: inner_width,
                },
                theme,
            ));
        }
        _ => {
            let unavailable = t!(strings::WINDOW_UNAVAILABLE).to_string();
            summary.extend(text_rows(
                &window_label,
                &unavailable,
                true,
                label_width,
                inner_width,
                theme,
            ));
        }
    }
    if report.window.is_none() {
        summary.push(Line::from(Span::styled(
            format!("  {}", t!("context.read_only_estimate")),
            Style::default().fg(theme.text_faint),
        )));
    }
    box_lines(
        Some(t!("context.summary_title").as_ref()),
        None,
        summary,
        width,
        false,
        PanelTone::Default,
        theme,
    )
}

fn render_usage_box(
    totals: &UsageTotals,
    label_width: usize,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let inner_width = width.saturating_sub(4).max(1);
    let requests = totals.requests().to_string();
    let input = format_tokens(totals.total_input());
    let output = format_tokens(totals.total_output());
    let cache = totals.cache_share().map_or_else(
        || SKIP.to_owned(),
        |ratio| format!("{}%", (ratio.clamp(0.0, 1.0) * 100.0).round() as u64),
    );
    let requests_label = t!("context.usage_requests").to_string();
    let input_label = t!("context.usage_input").to_string();
    let output_label = t!("context.usage_output").to_string();
    let cache_label = t!("context.usage_cache").to_string();
    let rows = [
        (requests_label.as_str(), requests.as_str(), false),
        (input_label.as_str(), input.as_str(), false),
        (output_label.as_str(), output.as_str(), false),
        (
            cache_label.as_str(),
            cache.as_str(),
            totals.cache_share().is_none(),
        ),
    ];
    let usage = rows
        .iter()
        .flat_map(|(label, value, muted)| {
            text_rows(label, value, *muted, label_width, inner_width, theme)
        })
        .collect();
    box_lines(
        Some(t!("context.usage_title").as_ref()),
        None,
        usage,
        width,
        false,
        PanelTone::Default,
        theme,
    )
}

fn text_rows(
    label: &str,
    value: &str,
    muted: bool,
    label_width: usize,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let value_style = Style::default().fg(if muted { theme.text_muted } else { theme.text });
    let value_budget = width.saturating_sub(label_width + 3).max(1);
    let indent = " ".repeat(label_width + 2);
    wrap_line(value, value_budget)
        .into_iter()
        .enumerate()
        .map(|(index, segment)| {
            if index == 0 {
                Line::from(vec![
                    Span::raw("  "),
                    Span::styled(
                        format!("{label:<label_width$}"),
                        Style::default().fg(theme.text_muted),
                    ),
                    Span::styled(segment, value_style),
                ])
            } else {
                Line::from(vec![
                    Span::raw(indent.clone()),
                    Span::styled(segment, value_style),
                ])
            }
        })
        .collect()
}

struct MeasureRowSpec<'a> {
    label: &'a str,
    value: &'a str,
    part: u64,
    total: u64,
    label_width: usize,
    width: usize,
}

fn measure_rows(spec: &MeasureRowSpec<'_>, theme: &Theme) -> Vec<Line<'static>> {
    let MeasureRowSpec {
        label,
        value,
        part,
        total,
        label_width,
        width,
    } = *spec;
    let ratio = if total == 0 {
        0
    } else {
        ((part as f64 / total as f64).clamp(0.0, 1.0) * 100.0).round() as u64
    };
    let meter_style = if ratio >= 90 {
        Style::default()
            .fg(theme.error)
            .add_modifier(Modifier::BOLD)
    } else if ratio >= 70 {
        Style::default().fg(theme.warning)
    } else {
        Style::default().fg(theme.success)
    };
    let meter = meter_bar(part, total, 10);
    let meter_width = display_width(&meter);
    let value_budget_with_meter = width.saturating_sub(label_width + meter_width + 5).max(1);
    let value_fits_inline = display_width(value) <= value_budget_with_meter;
    if value_fits_inline {
        return vec![Line::from(vec![
            Span::raw("  "),
            Span::styled(
                format!("{label:<label_width$}"),
                Style::default().fg(theme.text_muted),
            ),
            Span::styled(value.to_owned(), Style::default().fg(theme.text)),
            Span::raw(" "),
            Span::styled(meter, meter_style),
        ])];
    }
    let mut lines = text_rows(label, value, false, label_width, width, theme);
    lines.push(Line::from(vec![
        Span::raw(" ".repeat(label_width + 2)),
        Span::styled(meter, meter_style),
    ]));
    lines
}

fn section_label(kind: ContextSectionKind) -> String {
    let key = match kind {
        ContextSectionKind::AcpSystemPrompt => strings::SECTION_ACP_SYSTEM_PROMPT,
        ContextSectionKind::Skills => strings::SECTION_SKILLS,
        ContextSectionKind::Mcp => strings::SECTION_MCP,
        ContextSectionKind::MemoryIndex => strings::SECTION_MEMORY,
        ContextSectionKind::Plan => strings::SECTION_PLAN,
        ContextSectionKind::AgentPrompt => strings::SECTION_AGENT_PROMPT,
        ContextSectionKind::ToolSchemas => strings::SECTION_TOOLS,
        ContextSectionKind::Conversation => strings::SECTION_CONVERSATION,
    };
    t!(key).to_string()
}

fn meter_bar(part: u64, total: u64, bar_width: usize) -> String {
    if total == 0 || bar_width == 0 {
        return String::new();
    }
    let ratio = (part as f64 / total as f64).clamp(0.0, 1.0);
    let filled = ((ratio * bar_width as f64).round() as usize).min(bar_width);
    let empty = bar_width.saturating_sub(filled);
    let pct = (ratio * 100.0).round() as u64;
    format!("{}{} {:>3}%", "█".repeat(filled), "░".repeat(empty), pct)
}

fn format_tokens(tokens: u64) -> String {
    if tokens >= 999_500 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 9_950 {
        format!("{}k", (tokens + 500) / 1000)
    } else if tokens >= 1_000 {
        let tenths = (tokens + 50) / 100;
        if tenths.is_multiple_of(10) {
            format!("{}k", tenths / 10)
        } else {
            format!("{:.1}k", tokens as f64 / 1000.0)
        }
    } else {
        tokens.to_string()
    }
}
