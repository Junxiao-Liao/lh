use lh_core::{ContextReport, ContextSectionKind, UsageTotals};
use ratatui::{
    style::Style,
    text::{Line, Span},
};
use rust_i18n::t;

use super::strings;
use crate::{
    theme::Theme,
    ui::{KeyHint, KvRow, glyphs::SKIP, render_kv_row, render_section_header},
};

pub fn action_hints() -> Vec<KeyHint<'static>> {
    vec![KeyHint {
        key: "esc",
        label: "close",
    }]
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
    let width = width.max(24);
    let mut lines = Vec::new();

    lines.push(render_section_header("context breakdown", theme));
    let labels: Vec<String> = report
        .sections
        .iter()
        .map(|section| section_label(section.kind))
        .collect();
    let label_width = labels
        .iter()
        .map(|label| label.len())
        .max()
        .unwrap_or(14)
        .saturating_add(2)
        .min(22);

    let denom = report
        .window
        .filter(|&w| w > 0)
        .unwrap_or_else(|| report.total_estimated.max(1));

    for (section, label) in report.sections.iter().zip(labels.iter()) {
        if section.present {
            let value = format!("~{} tok", format_tokens(section.estimated_tokens));
            let meta = meter_bar(section.estimated_tokens, denom, 10);
            lines.push(render_kv_row(
                &KvRow {
                    label,
                    value: &value,
                    meta: &meta,
                    inherited: false,
                    focused: false,
                    muted_value: false,
                    prefix: None,
                },
                label_width,
                width,
                theme,
            ));
        } else {
            let absent = t!(strings::SECTION_ABSENT).to_string();
            lines.push(render_kv_row(
                &KvRow {
                    label,
                    value: &absent,
                    meta: "",
                    inherited: false,
                    focused: false,
                    muted_value: true,
                    prefix: None,
                },
                label_width,
                width,
                theme,
            ));
        }
    }

    lines.push(Line::default());
    lines.push(render_section_header("summary", theme));
    let summary_label_width = 16usize;

    let (est_label, est_value) = match &report.baseline {
        Some(baseline) => (
            "baseline",
            format!(
                "{} + ~{} trailing",
                format_tokens(baseline.reported.total_input() + baseline.reported.output),
                format_tokens(baseline.trailing_estimate)
            ),
        ),
        None => (
            "estimated",
            format!("~{} tok", format_tokens(report.total_estimated)),
        ),
    };
    lines.push(render_kv_row(
        &KvRow {
            label: est_label,
            value: &est_value,
            meta: "",
            inherited: false,
            focused: false,
            muted_value: false,
            prefix: None,
        },
        summary_label_width,
        width,
        theme,
    ));

    match (report.window, report.free_space) {
        (Some(window), Some(free)) => {
            let window_value = format!(
                "{} ({} free)",
                format_tokens(window),
                format_tokens(free)
            );
            let meta = meter_bar(report.total_estimated, window, 10);
            lines.push(render_kv_row(
                &KvRow {
                    label: "window",
                    value: &window_value,
                    meta: &meta,
                    inherited: false,
                    focused: false,
                    muted_value: false,
                    prefix: None,
                },
                summary_label_width,
                width,
                theme,
            ));
        }
        _ => {
            let unavailable = t!(strings::WINDOW_UNAVAILABLE).to_string();
            lines.push(render_kv_row(
                &KvRow {
                    label: "window",
                    value: &unavailable,
                    meta: "",
                    inherited: false,
                    focused: false,
                    muted_value: true,
                    prefix: None,
                },
                summary_label_width,
                width,
                theme,
            ));
        }
    }

    if let Some(totals) = totals {
        lines.push(Line::default());
        lines.push(render_section_header("session usage", theme));

        let requests = totals.requests().to_string();
        let input = format_tokens(totals.total_input());
        let output = format_tokens(totals.total_output());
        let cache = totals
            .cache_share()
            .map(|ratio| format!("{}%", (ratio.clamp(0.0, 1.0) * 100.0).round() as u64))
            .unwrap_or_else(|| SKIP.to_owned());
        let cache_muted = totals.cache_share().is_none();

        let rows = [
            ("requests", requests.as_str(), false),
            ("input", input.as_str(), false),
            ("output", output.as_str(), false),
            ("cache hit", cache.as_str(), cache_muted),
        ];
        for (label, value, muted_value) in rows {
            lines.push(render_kv_row(
                &KvRow {
                    label,
                    value,
                    meta: "",
                    inherited: false,
                    focused: false,
                    muted_value,
                    prefix: None,
                },
                summary_label_width,
                width,
                theme,
            ));
        }
    }

    if report.window.is_none() {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            "  read-only estimate",
            Style::default().fg(theme.text_faint),
        )));
    }

    lines
}

fn section_label(kind: ContextSectionKind) -> String {
    let key = match kind {
        ContextSectionKind::Guidance => strings::SECTION_GUIDANCE,
        ContextSectionKind::Skills => strings::SECTION_SKILLS,
        ContextSectionKind::MemoryIndex => strings::SECTION_MEMORY,
        ContextSectionKind::Plan => strings::SECTION_PLAN,
        ContextSectionKind::AgentCatalog => strings::SECTION_AGENT_CATALOG,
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
