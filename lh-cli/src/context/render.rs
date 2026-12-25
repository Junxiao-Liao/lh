use std::cmp::Reverse;

use lh_core::api::session::{ContextReport, ContextSection, ContextSectionKind, UsageTotals};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::strings;
use crate::{
    theme::Theme,
    ui::{PanelTone, box_lines, display_width, format_tokens, glyphs::SKIP},
};

const BAR_WIDTH: usize = 10;
const BAR_AND_PERCENT_WIDTH: usize = BAR_WIDTH + 5;
const COLUMN_GAP: usize = 2;

pub fn action_hints() -> Vec<(String, String)> {
    vec![
        ("↑↓".to_owned(), t!("context.hint_scroll").to_string()),
        ("esc".to_owned(), t!("context.hint_close").to_string()),
    ]
}

pub fn render(
    report: &ContextReport,
    totals: Option<&UsageTotals>,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let request = request_rows(report, theme);
    let session = totals.map_or_default(session_rows);
    let columns = Columns::of(request.iter().chain(&session));
    let mut lines = render_box("context.request_title", &request, columns, width, theme);
    if !session.is_empty() {
        lines.push(Line::default());
        lines.extend(render_box(
            "context.session_title",
            &session,
            columns,
            width,
            theme,
        ));
    }
    lines
}

struct Row {
    label: String,
    value: String,
    share: Option<Share>,
    is_total: bool,
}

struct Share {
    ratio: f64,
    color: Color,
}

#[derive(Clone, Copy)]
struct Columns {
    label: usize,
    value: usize,
}

impl Columns {
    fn of<'a>(rows: impl Iterator<Item = &'a Row>) -> Self {
        rows.fold(Self { label: 0, value: 0 }, |columns, row| Self {
            label: columns.label.max(display_width(&row.label)),
            value: columns.value.max(display_width(&row.value)),
        })
    }
}

fn request_rows(report: &ContextReport, theme: &Theme) -> Vec<Row> {
    let mut sections = report
        .sections
        .iter()
        .filter(|section| section.present)
        .collect::<Vec<_>>();
    sections.sort_by_key(|section| Reverse(section.estimated_tokens));
    let whole = report.window.unwrap_or_else(|| {
        sections
            .iter()
            .map(|section| section.estimated_tokens)
            .sum()
    });
    std::iter::once(in_use_row(report, theme))
        .chain(
            sections
                .into_iter()
                .map(|section| section_row(section, whole, theme)),
        )
        .collect()
}

fn in_use_row(report: &ContextReport, theme: &Theme) -> Row {
    let estimated = if report.baseline.is_some() { "" } else { "~" };
    let tokens = format!("{estimated}{}", format_tokens(report.total_estimated));
    Row {
        label: t!("context.in_use").to_string(),
        value: match report.window {
            Some(window) => t!(
                "context.in_use_of",
                tokens = tokens,
                window = format_tokens(window)
            )
            .to_string(),
            None => tokens,
        },
        share: report.window.map(|window| {
            let ratio = ratio(report.total_estimated, window);
            Share {
                ratio,
                color: fill_color(ratio, theme),
            }
        }),
        is_total: true,
    }
}

fn section_row(section: &ContextSection, whole: u64, theme: &Theme) -> Row {
    Row {
        label: t!(section_label(section.kind)).to_string(),
        value: format!("~{}", format_tokens(section.estimated_tokens)),
        share: Some(Share {
            ratio: ratio(section.estimated_tokens, whole),
            color: theme.text_muted,
        }),
        is_total: false,
    }
}

fn session_rows(totals: &UsageTotals) -> Vec<Row> {
    let cache_hit = totals.cache_share().map_or_else(
        || SKIP.to_owned(),
        |ratio| format!("{}%", percent(ratio.clamp(0.0, 1.0))),
    );
    [
        (t!("context.usage_requests"), totals.requests().to_string()),
        (
            t!("context.usage_input"),
            format_tokens(totals.total_input()),
        ),
        (
            t!("context.usage_output"),
            format_tokens(totals.total_output()),
        ),
        (t!("context.usage_cache"), cache_hit),
    ]
    .into_iter()
    .map(|(label, value)| Row {
        label: label.to_string(),
        value,
        share: None,
        is_total: false,
    })
    .collect()
}

fn render_box(
    title_key: &str,
    rows: &[Row],
    columns: Columns,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let inner_width = width.saturating_sub(4).max(1);
    let has_room_for_bars =
        columns.label + columns.value + BAR_AND_PERCENT_WIDTH + 3 * COLUMN_GAP <= inner_width;
    box_lines(
        Some(t!(title_key).as_ref()),
        None,
        rows.iter()
            .map(|row| render_row(row, columns, has_room_for_bars, theme))
            .collect(),
        width.max(1),
        false,
        PanelTone::Default,
        theme,
    )
}

fn render_row(row: &Row, columns: Columns, shows_bar: bool, theme: &Theme) -> Line<'static> {
    let gap = " ".repeat(COLUMN_GAP);
    let (label_style, value_style) = if row.is_total {
        let strong = Style::default().fg(theme.text).add_modifier(Modifier::BOLD);
        (strong, strong)
    } else {
        (
            Style::default().fg(theme.text_muted),
            Style::default().fg(theme.text),
        )
    };
    let padding = |text: &str, column: usize| " ".repeat(column - display_width(text));
    let mut spans = vec![
        Span::raw(gap.clone()),
        Span::styled(row.label.clone(), label_style),
        Span::raw(padding(&row.label, columns.label)),
        Span::raw(gap.clone()),
        Span::raw(padding(&row.value, columns.value)),
        Span::styled(row.value.clone(), value_style),
    ];
    if let Some(share) = row.share.as_ref().filter(|_| shows_bar) {
        let filled = ((share.ratio * BAR_WIDTH as f64).round() as usize).min(BAR_WIDTH);
        spans.extend([
            Span::raw(gap),
            Span::styled(
                format!(
                    "{}{} {:>3}%",
                    "█".repeat(filled),
                    "░".repeat(BAR_WIDTH - filled),
                    percent(share.ratio)
                ),
                Style::default().fg(share.color),
            ),
        ]);
    }
    Line::from(spans)
}

fn ratio(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        part as f64 / whole as f64
    }
}

fn percent(ratio: f64) -> u64 {
    (ratio * 100.0).round() as u64
}

fn fill_color(ratio: f64, theme: &Theme) -> Color {
    match percent(ratio) {
        90.. => theme.error,
        70.. => theme.warning,
        _ => theme.success,
    }
}

fn section_label(kind: ContextSectionKind) -> &'static str {
    match kind {
        ContextSectionKind::AcpSystemPrompt => strings::SECTION_ACP_SYSTEM_PROMPT,
        ContextSectionKind::AgentPrompt => strings::SECTION_AGENT_PROMPT,
        ContextSectionKind::Skills => strings::SECTION_SKILLS,
        ContextSectionKind::Mcp => strings::SECTION_MCP,
        ContextSectionKind::MemoryIndex => strings::SECTION_MEMORY,
        ContextSectionKind::Plan => strings::SECTION_PLAN,
        ContextSectionKind::ToolSchemas => strings::SECTION_TOOLS,
        ContextSectionKind::Conversation => strings::SECTION_CONVERSATION,
    }
}
