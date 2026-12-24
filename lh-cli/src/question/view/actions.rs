use lh_core::api::tools::QuestionAnswer;
use rust_i18n::t;

use super::{QuestionEntryState, QuestionFocus, QuestionInputOutcome, QuestionView};
use crate::{
    composer::Editor,
    question::strings::{
        EMPTY_ANSWER, EMPTY_MULTI_SELECTION, NOTE_SUFFIX, REVIEW_EMPTY_ERROR, REVIEW_UNANSWERED,
    },
};

impl QuestionView {
    pub fn go_to_tab(&mut self, index: usize) {
        let max_tab = self.tab_count().saturating_sub(1);
        self.current = index.min(max_tab);
        self.validation_message = None;
        self.scroll = 0;
        self.scroll_to_selection = false;
        self.focus = match self.current_entry() {
            Some(entry) if !entry.has_options() => QuestionFocus::CustomAnswer,
            _ => QuestionFocus::Options,
        };
    }

    pub fn prev_tab(&mut self) {
        if self.current > 0 {
            self.go_to_tab(self.current - 1);
        }
    }

    pub fn next_tab(&mut self) {
        let max_tab = self.tab_count().saturating_sub(1);
        if self.current < max_tab {
            self.go_to_tab(self.current + 1);
        }
    }

    pub fn focus_boundary(&mut self, last: bool) {
        self.validation_message = None;
        if self.is_in_review() {
            self.review_selected = usize::from(last);
        } else if let Some(entry) = self.current_entry_mut() {
            entry.cursor = if last {
                entry.row_count().saturating_sub(1)
            } else {
                0
            };
        }
        self.scroll_to_selection = true;
    }

    pub fn move_up(&mut self) {
        self.validation_message = None;
        if self.is_in_review() {
            self.review_selected = self.review_selected.checked_sub(1).unwrap_or(1);
            self.scroll_to_selection = true;
            return;
        }
        if let Some(entry) = self.current_entry_mut() {
            let count = entry.row_count();
            if count == 0 {
                return;
            }
            entry.cursor = entry.cursor.checked_sub(1).unwrap_or(count - 1);
            self.scroll_to_selection = true;
        }
    }

    pub fn move_down(&mut self) {
        self.validation_message = None;
        if self.is_in_review() {
            self.review_selected = (self.review_selected + 1) % 2;
            self.scroll_to_selection = true;
            return;
        }
        if let Some(entry) = self.current_entry_mut() {
            let count = entry.row_count();
            if count == 0 {
                return;
            }
            entry.cursor = (entry.cursor + 1) % count;
            self.scroll_to_selection = true;
        }
    }

    pub fn toggle_current_choice(&mut self) {
        self.validation_message = None;
        let Some(entry) = self.current_entry_mut() else {
            return;
        };
        if !entry.item.allow_multiple {
            return;
        }
        let cursor = entry.cursor;
        self.toggle_choice_at(cursor);
    }

    pub fn toggle_choice_at(&mut self, index: usize) {
        self.validation_message = None;
        let Some(entry) = self.current_entry_mut() else {
            return;
        };
        if !entry.item.allow_multiple {
            return;
        }
        if let Some(slot) = entry.checked.get_mut(index) {
            *slot = !*slot;
            entry.cursor = index;
            self.scroll_to_selection = true;
        } else if entry.other_index() == Some(index) {
            entry.cursor = index;
            self.focus = QuestionFocus::CustomAnswer;
        }
    }

    pub fn activate_row(&mut self, index: usize) -> QuestionInputOutcome {
        self.validation_message = None;
        if self.is_in_review() {
            self.review_selected = index.min(1);
            return self.confirm_review();
        }
        let Some(entry) = self.current_entry_mut() else {
            return QuestionInputOutcome::Pending;
        };
        if index >= entry.row_count() {
            return QuestionInputOutcome::Pending;
        }
        entry.cursor = index;
        if entry.item.allow_multiple {
            if entry.next_button_index() == Some(index) {
                return self.advance_from_multiple();
            }
            self.toggle_choice_at(index);
            return QuestionInputOutcome::Pending;
        }
        if entry.other_index() == Some(index) {
            self.focus = QuestionFocus::CustomAnswer;
            return QuestionInputOutcome::Pending;
        }
        entry.chosen_single = Some(index);
        self.advance_or_submit_single()
    }

    pub fn confirm(&mut self) -> QuestionInputOutcome {
        self.validation_message = None;
        if self.is_in_review() {
            return self.confirm_review();
        }
        match self.focus {
            QuestionFocus::Note => {
                self.close_note();
                QuestionInputOutcome::Pending
            }
            QuestionFocus::CustomAnswer => self.confirm_custom_answer(),
            QuestionFocus::Options => {
                let cursor = self.current_entry().map_or(0, |entry| entry.cursor);
                self.activate_row(cursor)
            }
        }
    }

    pub fn quick_select(&mut self, ch: char) -> QuestionInputOutcome {
        if self.is_editing_text() {
            return QuestionInputOutcome::Pending;
        }
        let Some(digit) = ch.to_digit(10) else {
            return QuestionInputOutcome::Pending;
        };
        if digit < 1 {
            return QuestionInputOutcome::Pending;
        }
        let index = (digit - 1) as usize;
        if self.is_in_review() {
            if index < 2 {
                self.review_selected = index;
                return self.confirm_review();
            }
            return QuestionInputOutcome::Pending;
        }
        let choice_count = self
            .current_entry()
            .map_or(0, QuestionEntryState::choice_count);
        if index < choice_count {
            return self.activate_row(index);
        }
        QuestionInputOutcome::Pending
    }

    pub fn enter_custom_answer(&mut self) {
        if self.is_in_review() {
            return;
        }
        let Some(entry) = self.current_entry_mut() else {
            return;
        };
        if !entry.item.allow_freeform {
            return;
        }
        if let Some(other) = entry.other_index() {
            entry.cursor = other;
        }
        self.focus = QuestionFocus::CustomAnswer;
        self.validation_message = None;
    }

    pub fn open_note(&mut self) {
        if !self.is_in_review()
            && self
                .current_entry()
                .is_some_and(QuestionEntryState::has_options)
        {
            self.focus = QuestionFocus::Note;
            self.validation_message = None;
        }
    }

    pub fn close_note(&mut self) {
        if self
            .current_entry()
            .is_some_and(QuestionEntryState::has_options)
        {
            self.focus = QuestionFocus::Options;
        }
        self.validation_message = None;
    }

    pub fn leave_editor_or_cancel(&mut self) -> QuestionInputOutcome {
        if self.is_in_review() {
            return QuestionInputOutcome::Answer(QuestionAnswer::Cancelled);
        }
        let has_options = self
            .current_entry()
            .is_some_and(QuestionEntryState::has_options);
        match self.focus {
            QuestionFocus::Note => {
                self.close_note();
                QuestionInputOutcome::Pending
            }
            QuestionFocus::CustomAnswer if has_options => {
                self.focus = QuestionFocus::Options;
                self.validation_message = None;
                QuestionInputOutcome::Pending
            }
            QuestionFocus::Options | QuestionFocus::CustomAnswer => {
                QuestionInputOutcome::Answer(QuestionAnswer::Cancelled)
            }
        }
    }

    pub fn insert_text(&mut self, text: &str) {
        if let Some(editor) = self.active_editor_mut() {
            editor.insert(text);
            self.validation_message = None;
        }
    }

    pub fn backspace(&mut self) {
        if let Some(editor) = self.active_editor_mut() {
            editor.backspace();
            self.validation_message = None;
        }
    }

    pub fn scroll_up(&mut self, step: usize) {
        self.scroll = self.scroll.saturating_sub(step);
        self.scroll_to_selection = false;
    }

    pub fn scroll_down(&mut self, step: usize) {
        self.scroll = self.scroll.saturating_add(step);
        self.scroll_to_selection = false;
    }

    pub fn set_scroll(&mut self, offset: usize) {
        self.scroll = offset;
        self.scroll_to_selection = false;
    }

    pub fn clamp_scroll(&mut self, effective_offset: usize, max_offset: usize) {
        if self.scroll_to_selection {
            self.scroll = effective_offset.min(max_offset);
            self.scroll_to_selection = false;
        } else {
            self.scroll = self.scroll.min(max_offset);
        }
    }

    pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        if self.is_in_review() {
            return None;
        }
        let focus = self.focus;
        let entry = self.current_entry_mut()?;
        match focus {
            QuestionFocus::Options => None,
            QuestionFocus::CustomAnswer => Some(&mut entry.custom_editor),
            QuestionFocus::Note => Some(&mut entry.note_editor),
        }
    }

    pub fn will_commit_immediately(&self, index: usize) -> bool {
        if self.is_in_review() {
            return true;
        }
        let Some(entry) = self.current_entry() else {
            return false;
        };
        !entry.item.allow_multiple && self.hide_submit_tab() && index < entry.item.options.len()
    }

    fn confirm_custom_answer(&mut self) -> QuestionInputOutcome {
        let Some(entry) = self.current_entry_mut() else {
            return QuestionInputOutcome::Pending;
        };
        if entry.item.allow_multiple && entry.has_options() {
            self.focus = QuestionFocus::Options;
            self.validation_message = None;
            return QuestionInputOutcome::Pending;
        }
        if entry.trimmed_custom().is_none() {
            self.validation_message = Some(t!(EMPTY_ANSWER).to_string());
            return QuestionInputOutcome::Pending;
        }
        if let Some(other) = entry.other_index() {
            entry.chosen_single = Some(other);
        }
        self.advance_or_submit_single()
    }

    fn advance_or_submit_single(&mut self) -> QuestionInputOutcome {
        if self.hide_submit_tab() {
            let reply = self.format_all_answers();
            return QuestionInputOutcome::Answer(QuestionAnswer::Answered(reply));
        }
        self.next_tab();
        QuestionInputOutcome::Pending
    }

    fn advance_from_multiple(&mut self) -> QuestionInputOutcome {
        if self.items.len() == 1
            && self
                .current_entry()
                .is_some_and(|entry| entry.checked_count() == 0)
        {
            self.validation_message = Some(t!(EMPTY_MULTI_SELECTION).to_string());
            return QuestionInputOutcome::Pending;
        }
        self.next_tab();
        QuestionInputOutcome::Pending
    }

    fn confirm_review(&mut self) -> QuestionInputOutcome {
        if self.review_selected == 1 {
            return QuestionInputOutcome::Answer(QuestionAnswer::Cancelled);
        }
        if !self.any_answered() {
            self.validation_message = Some(t!(REVIEW_EMPTY_ERROR).to_string());
            return QuestionInputOutcome::Pending;
        }
        QuestionInputOutcome::Answer(QuestionAnswer::Answered(self.format_all_answers()))
    }

    fn format_all_answers(&self) -> String {
        if self.items.len() == 1
            && let Some(first) = self.items.first()
        {
            return first.formatted_single_question_reply().unwrap_or_default();
        }
        let unanswered = t!(REVIEW_UNANSWERED).to_string();
        self.items
            .iter()
            .map(|entry| {
                let mut block = format!("Q: {}\n", entry.item.question);
                match entry.formatted_base_answer() {
                    Some(answer) if answer.contains('\n') => {
                        block.push_str(&format!("A:\n{answer}"));
                    }
                    Some(answer) => block.push_str(&format!("A: {answer}")),
                    None => block.push_str(&format!("A: {unanswered}")),
                }
                if let Some(note) = entry.trimmed_note() {
                    block.push_str(t!(NOTE_SUFFIX, note = note.as_str()).as_ref());
                }
                block
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}
