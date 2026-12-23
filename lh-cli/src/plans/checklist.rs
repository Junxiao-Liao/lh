use lh_core::api::session::{PlanEntry, PlanEntryPriority, PlanEntryStatus};
use ratatui::style::Color;
use rust_i18n::t;

use super::strings::{EMPTY, SUMMARY};
use crate::{theme::Theme, ui::glyphs};

pub fn status_glyph(status: PlanEntryStatus) -> &'static str {
    match status {
        PlanEntryStatus::Pending => glyphs::CHECK_TODO,
        PlanEntryStatus::InProgress => glyphs::CHECK_PROGRESS,
        PlanEntryStatus::Completed => glyphs::CHECK_DONE,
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
