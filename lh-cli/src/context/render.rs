//! Rendering for the read-only context view: sections with their local
//! estimates, the reported baseline plus estimated trailing change, and free
//! space. Absent sections read as absent; unknown figures read as unavailable.

use lh_core::{ContextReport, ContextSectionKind};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::strings;
use crate::theme::Theme;

pub fn render(report: &ContextReport, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let _ = width;
    let mut lines = vec![Line::from(Span::styled(
        t!(strings::TITLE).to_string(),
        Style::default().fg(theme.accent).add_modifier(Modifier::BOLD),
    ))];
    for section in &report.sections {
        let label = section_label(section.kind);
        let figure = if section.present {
            t!(strings::SECTION_TOKENS, tokens = section.estimated_tokens).to_string()
        } else {
            t!(strings::SECTION_ABSENT).to_string()
        };
        lines.push(Line::from(vec![
            Span::styled(format!("{label}: "), Style::default().fg(theme.text_muted)),
            Span::styled(figure, Style::default().fg(theme.text)),
        ]));
    }
    lines.push(Line::from(""));
    match &report.baseline {
        Some(baseline) => lines.push(Line::from(Span::styled(
            t!(
                strings::BASELINE,
                reported = baseline.reported.total_input() + baseline.reported.output,
                trailing = baseline.trailing_estimate
            )
            .to_string(),
            Style::default().fg(theme.text),
        ))),
        None => lines.push(Line::from(Span::styled(
            t!(strings::ESTIMATED, tokens = report.total_estimated).to_string(),
            Style::default().fg(theme.text),
        ))),
    }
    match (report.window, report.free_space) {
        (Some(window), Some(free)) => lines.push(Line::from(Span::styled(
            t!(strings::WINDOW, window = window, free = free).to_string(),
            Style::default().fg(theme.text),
        ))),
        _ => lines.push(Line::from(Span::styled(
            t!(strings::WINDOW_UNAVAILABLE).to_string(),
            Style::default().fg(theme.text_muted),
        ))),
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        t!(strings::HINT).to_string(),
        Style::default().fg(theme.text_faint),
    )));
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