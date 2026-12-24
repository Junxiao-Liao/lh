use lh_core::api::session::{PlanEntry, PlanEntryPriority, PlanEntryStatus};
use rust_i18n::t;

use super::strings::EMPTY_CONTENT;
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
    pub editing_new: bool,
    pub message: Option<String>,
    pub message_is_error: bool,
    pub scroll_offset: Option<usize>,
}

impl PlanEditor {
    pub fn new(entries: Vec<PlanEntry>) -> Self {
        Self {
            entries,
            selected: 0,
            edit: None,
            editing_new: false,
            message: None,
            message_is_error: false,
            scroll_offset: None,
        }
    }

    pub fn move_up(&mut self) {
        self.selected = self
            .selected
            .checked_sub(1)
            .unwrap_or(self.entries.len().saturating_sub(1));
        self.scroll_offset = None;
    }

    pub fn move_down(&mut self) {
        if !self.entries.is_empty() {
            self.selected = (self.selected + 1) % self.entries.len();
        }
        self.scroll_offset = None;
    }

    pub fn move_page_up(&mut self) {
        for _ in 0..8 {
            if self.entries.is_empty() {
                break;
            }
            self.selected = self.selected.saturating_sub(1);
        }
        self.scroll_offset = None;
    }

    pub fn move_page_down(&mut self) {
        for _ in 0..8 {
            if self.entries.is_empty() {
                break;
            }
            self.selected = (self.selected + 1).min(self.entries.len().saturating_sub(1));
        }
        self.scroll_offset = None;
    }

    pub fn start_edit(&mut self) {
        if let Some(entry) = self.entries.get(self.selected) {
            let mut editor = Editor::new();
            editor.set_text(&entry.content);
            self.edit = Some(editor);
            self.editing_new = false;
            self.message = None;
        }
    }

    pub fn edit_input(&mut self, text: &str) {
        if let Some(editor) = &mut self.edit {
            editor.insert(&text.replace(['\r', '\n'], " "));
        }
    }

    pub fn edit_backspace(&mut self) {
        if let Some(editor) = &mut self.edit {
            editor.backspace();
        }
    }

    pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        self.edit.as_mut()
    }

    pub fn confirm_edit(&mut self) -> PlanOutcome {
        let Some(editor) = self.edit.take() else {
            return PlanOutcome::None;
        };
        let content = editor.text().trim().to_owned();
        if content.is_empty() {
            self.message = Some(t!(EMPTY_CONTENT).to_string());
            self.message_is_error = true;
            self.edit = Some(editor);
            return PlanOutcome::None;
        }
        self.editing_new = false;
        if let Some(entry) = self.entries.get_mut(self.selected) {
            entry.content = content;
        }
        self.write()
    }

    pub fn cancel(&mut self) -> PlanOutcome {
        if self.edit.take().is_some() {
            if self.editing_new && self.selected < self.entries.len() {
                self.entries.remove(self.selected);
                self.selected = self.selected.min(self.entries.len().saturating_sub(1));
            }
            self.editing_new = false;
            self.message = None;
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
            content: String::new(),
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
        self.scroll_offset = None;
        self.edit = Some(Editor::new());
        self.editing_new = true;
        self.message = None;
        PlanOutcome::None
    }

    pub fn remove_entry(&mut self) -> PlanOutcome {
        if self.entries.is_empty() {
            return PlanOutcome::None;
        }
        self.entries.remove(self.selected);
        self.selected = self.selected.min(self.entries.len().saturating_sub(1));
        self.scroll_offset = None;
        self.write()
    }

    pub fn set_scroll(&mut self, offset: usize) {
        self.scroll_offset = Some(offset);
    }

    fn write(&mut self) -> PlanOutcome {
        self.message = None;
        PlanOutcome::Write(self.entries.clone())
    }
}
