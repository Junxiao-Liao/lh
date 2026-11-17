//! Pure checklist rendering shared by the transcript block and the `/plan`
//! editor: one line per entry, a status glyph paired with the content so
//! state never relies on color alone.

use lh_core::{PlanEntry, PlanEntryPriority, PlanEntryStatus};
use ratatui::style::Color;
use rust_i18n::t;

use super::strings::{EMPTY, SUMMARY};
use crate::theme::Theme;

pub fn status_glyph(status: PlanEntryStatus) -> &'static str {
    match status {
        PlanEntryStatus::Pending => "○",
        PlanEntryStatus::InProgress => "◐",
        PlanEntryStatus::Completed => "✓",
    }
}

pub fn status_color(status: PlanEntryStatus, theme: &Theme) -> Color {
    match status {
        PlanEntryStatus::Pending => theme.text_muted,
        PlanEntryStatus::InProgress => theme.accent,
        PlanEntryStatus::Completed => theme.success,
    }
}

pub fn entry_line(entry: &PlanEntry) -> String {
    let priority = match entry.priority {
        PlanEntryPriority::High => " · high",
        PlanEntryPriority::Low => " · low",
        PlanEntryPriority::Medium => "",
    };
    format!("{} {}{priority}", status_glyph(entry.status), entry.content)
}

pub fn summary(entries: &[PlanEntry]) -> String {
    let completed = entries
        .iter()
        .filter(|entry| entry.status == PlanEntryStatus::Completed)
        .count();
    t!(SUMMARY, completed = completed, total = entries.len()).to_string()
}

pub fn header(entries: &[PlanEntry]) -> String {
    if entries.is_empty() {
        t!(EMPTY).to_string()
    } else {
        summary(entries)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn entry(content: &str, status: PlanEntryStatus, priority: PlanEntryPriority) -> PlanEntry {
        PlanEntry {
            content: content.to_owned(),
            priority,
            status,
        }
    }

    #[test]
    fn lines_pair_a_glyph_with_content_and_mark_non_default_priority() {
        assert_eq!(
            entry_line(&entry("survey", PlanEntryStatus::Completed, PlanEntryPriority::High)),
            "✓ survey · high"
        );
        assert_eq!(
            entry_line(&entry("build", PlanEntryStatus::InProgress, PlanEntryPriority::Medium)),
            "◐ build"
        );
        assert_eq!(
            entry_line(&entry("polish", PlanEntryStatus::Pending, PlanEntryPriority::Low)),
            "○ polish · low"
        );
    }

    #[test]
    fn the_summary_counts_completed_entries() {
        let entries = vec![
            entry("a", PlanEntryStatus::Completed, PlanEntryPriority::Medium),
            entry("b", PlanEntryStatus::Pending, PlanEntryPriority::Medium),
        ];
        assert_eq!(summary(&entries), "plan · 1/2 completed");
    }
}