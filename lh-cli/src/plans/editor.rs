//! The `/plan` editor state: navigate the checklist, edit an entry's content,
//! cycle status and priority, add and remove entries. Every mutation applies
//! immediately as a whole-list write; Esc closes an edit first, then the
//! surface. Pure state; the app executes the outcomes against the runner.

use lh_core::{PlanEntry, PlanEntryPriority, PlanEntryStatus};
use rust_i18n::t;

use super::strings::{EMPTY_CONTENT, NEW_ENTRY};
use crate::composer::Editor;

#[derive(Clone, Debug)]
pub enum PlanOutcome {
    None,
    Write(Vec<PlanEntry>),
    Close,
}

pub struct PlanEditor {
    pub entries: Vec<PlanEntry>,
    pub selected: usize,
    pub edit: Option<Editor>,
    pub message: Option<String>,
}

impl PlanEditor {
    pub fn new(entries: Vec<PlanEntry>) -> Self {
        Self {
            entries,
            selected: 0,
            edit: None,
            message: None,
        }
    }

    pub fn move_up(&mut self) {
        self.selected = self.selected.checked_sub(1).unwrap_or(self.entries.len().saturating_sub(1));
    }

    pub fn move_down(&mut self) {
        if !self.entries.is_empty() {
            self.selected = (self.selected + 1) % self.entries.len();
        }
    }

    pub fn start_edit(&mut self) {
        if let Some(entry) = self.entries.get(self.selected) {
            let mut editor = Editor::new();
            editor.set_text(&entry.content);
            self.edit = Some(editor);
            self.message = None;
        }
    }

    pub fn edit_input(&mut self, text: &str) {
        if let Some(editor) = &mut self.edit {
            editor.insert(text);
        }
    }

    pub fn edit_backspace(&mut self) {
        if let Some(editor) = &mut self.edit {
            editor.backspace();
        }
    }

    pub fn confirm_edit(&mut self) -> PlanOutcome {
        let Some(editor) = self.edit.take() else {
            return PlanOutcome::None;
        };
        let content = editor.text();
        if content.trim().is_empty() {
            self.message = Some(t!(EMPTY_CONTENT).to_string());
            self.edit = Some(editor);
            return PlanOutcome::None;
        }
        self.entries[self.selected].content = content;
        self.write()
    }

    /// Esc: close an edit first, then the surface.
    pub fn cancel(&mut self) -> PlanOutcome {
        if self.edit.take().is_some() {
            PlanOutcome::None
        } else {
            PlanOutcome::Close
        }
    }

    pub fn cycle_status(&mut self) -> PlanOutcome {
        let Some(entry) = self.entries.get_mut(self.selected) else {
            return PlanOutcome::None;
        };
        entry.status = match entry.status {
            PlanEntryStatus::Pending => PlanEntryStatus::InProgress,
            PlanEntryStatus::InProgress => PlanEntryStatus::Completed,
            PlanEntryStatus::Completed => PlanEntryStatus::Pending,
        };
        self.write()
    }

    pub fn cycle_priority(&mut self) -> PlanOutcome {
        let Some(entry) = self.entries.get_mut(self.selected) else {
            return PlanOutcome::None;
        };
        entry.priority = match entry.priority {
            PlanEntryPriority::High => PlanEntryPriority::Medium,
            PlanEntryPriority::Medium => PlanEntryPriority::Low,
            PlanEntryPriority::Low => PlanEntryPriority::High,
        };
        self.write()
    }

    pub fn add_entry(&mut self) -> PlanOutcome {
        let entry = PlanEntry {
            content: t!(NEW_ENTRY).to_string(),
            priority: PlanEntryPriority::Medium,
            status: PlanEntryStatus::Pending,
        };
        let position = if self.entries.is_empty() {
            0
        } else {
            self.selected + 1
        };
        self.entries.insert(position, entry);
        self.selected = position;
        self.write()
    }

    pub fn remove_entry(&mut self) -> PlanOutcome {
        if self.entries.is_empty() {
            return PlanOutcome::None;
        }
        self.entries.remove(self.selected);
        self.selected = self.selected.min(self.entries.len().saturating_sub(1));
        self.write()
    }

    fn write(&mut self) -> PlanOutcome {
        self.message = None;
        PlanOutcome::Write(self.entries.clone())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn entries() -> Vec<PlanEntry> {
        vec![
            PlanEntry {
                content: "survey".to_owned(),
                priority: PlanEntryPriority::Medium,
                status: PlanEntryStatus::Pending,
            },
            PlanEntry {
                content: "implement".to_owned(),
                priority: PlanEntryPriority::High,
                status: PlanEntryStatus::InProgress,
            },
        ]
    }

    #[test]
    fn navigation_wraps_over_the_list() {
        let mut editor = PlanEditor::new(entries());
        editor.move_up();
        assert_eq!(editor.selected, 1);
        editor.move_down();
        assert_eq!(editor.selected, 0);
    }

    #[test]
    fn editing_content_writes_the_whole_list() {
        let mut editor = PlanEditor::new(entries());
        editor.start_edit();
        editor.edit_input(" more");
        let outcome = editor.confirm_edit();
        let PlanOutcome::Write(written) = outcome else {
            panic!("expected a write");
        };
        assert_eq!(written[0].content, "survey more");
        assert_eq!(written[1], entries()[1]);
        assert!(editor.edit.is_none());
    }

    #[test]
    fn empty_content_is_refused_and_the_edit_stays_open() {
        let mut editor = PlanEditor::new(entries());
        editor.start_edit();
        for _ in 0.."survey".len() {
            editor.edit_backspace();
        }
        assert!(matches!(editor.confirm_edit(), PlanOutcome::None));
        assert!(editor.edit.is_some());
        assert!(editor.message.is_some());
        assert_eq!(editor.entries[0].content, "survey");
    }

    #[test]
    fn status_and_priority_cycle_through_the_protocol_values() {
        let mut editor = PlanEditor::new(entries());
        assert!(matches!(editor.cycle_status(), PlanOutcome::Write(_)));
        assert_eq!(editor.entries[0].status, PlanEntryStatus::InProgress);
        editor.cycle_status();
        assert_eq!(editor.entries[0].status, PlanEntryStatus::Completed);
        editor.cycle_status();
        assert_eq!(editor.entries[0].status, PlanEntryStatus::Pending);
        editor.cycle_priority();
        assert_eq!(editor.entries[0].priority, PlanEntryPriority::Low);
        editor.cycle_priority();
        assert_eq!(editor.entries[0].priority, PlanEntryPriority::High);
        editor.cycle_priority();
        assert_eq!(editor.entries[0].priority, PlanEntryPriority::Medium);
    }

    #[test]
    fn add_inserts_after_the_selection_and_remove_clamps() {
        let mut editor = PlanEditor::new(entries());
        assert!(matches!(editor.add_entry(), PlanOutcome::Write(_)));
        assert_eq!(editor.selected, 1);
        assert_eq!(editor.entries.len(), 3);
        assert_eq!(editor.entries[1].content, "new entry");
        editor.remove_entry();
        editor.remove_entry();
        editor.remove_entry();
        assert!(editor.entries.is_empty());
        assert_eq!(editor.selected, 0);
        assert!(matches!(editor.remove_entry(), PlanOutcome::None));
        assert!(matches!(editor.cycle_status(), PlanOutcome::None));
    }

    #[test]
    fn esc_closes_the_edit_before_the_surface() {
        let mut editor = PlanEditor::new(entries());
        editor.start_edit();
        assert!(matches!(editor.cancel(), PlanOutcome::None));
        assert!(editor.edit.is_none());
        assert!(matches!(editor.cancel(), PlanOutcome::Close));
    }
}