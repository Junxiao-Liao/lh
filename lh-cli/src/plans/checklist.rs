use lh_core::api::session::{PlanEntry, PlanEntryPriority, PlanEntryStatus};
use ratatui::style::Color;
use rust_i18n::t;

use super::strings::{PROGRESS, SUMMARY};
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
    t!(SUMMARY, progress = progress(entries)).to_string()
}

pub(super) fn progress(entries: &[PlanEntry]) -> String {
    let completed = entries
        .iter()
        .filter(|entry| entry.status == PlanEntryStatus::Completed)
        .count();
    t!(PROGRESS, completed = completed, total = entries.len()).to_string()
}
