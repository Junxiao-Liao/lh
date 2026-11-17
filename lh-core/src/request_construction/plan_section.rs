use rust_i18n::t;

use super::strings::PLAN_SECTION;
use crate::session_plan::PlanEntry;

/// The plan prefix section: the stored checklist rendered exactly, so the
/// model sees the same list the user edits.
pub fn render_plan_section(entries: &[PlanEntry]) -> String {
    let mut section = t!(PLAN_SECTION).to_string();
    for entry in entries {
        section.push_str(&format!(
            "\n- [{}] ({}) {}",
            entry.status.as_str(),
            entry.priority.as_str(),
            entry.content
        ));
    }
    section
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::session_plan::{PlanEntryPriority, PlanEntryStatus};

    #[test]
    fn the_section_lists_every_entry_with_status_and_priority() {
        let entries = vec![
            PlanEntry {
                content: "survey the code".to_owned(),
                priority: PlanEntryPriority::High,
                status: PlanEntryStatus::Completed,
            },
            PlanEntry {
                content: "implement the store".to_owned(),
                priority: PlanEntryPriority::Medium,
                status: PlanEntryStatus::InProgress,
            },
        ];
        let section = render_plan_section(&entries);
        assert!(section.starts_with("Current session plan."));
        assert!(section.contains("\n- [completed] (high) survey the code"));
        assert!(section.contains("\n- [in_progress] (medium) implement the store"));
    }
}