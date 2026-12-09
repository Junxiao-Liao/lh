use lh_core::{QuestionAnswer, QuestionItem, QuestionPrompt};
use rust_i18n::t;

use super::strings::{EMPTY_ANSWER, EMPTY_MULTI_SELECTION, REVIEW_EMPTY_ERROR, REVIEW_UNANSWERED};
use crate::composer::Editor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestionFocus {
    Options,
    CustomAnswer,
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuestionInputOutcome {
    Pending,
    Answer(QuestionAnswer),
}

pub struct QuestionEntryState {
    pub item: QuestionItem,
    pub cursor: usize,
    pub chosen_single: Option<usize>,
    pub checked: Vec<bool>,
    pub custom_editor: Editor,
    pub note_editor: Editor,
}

impl QuestionEntryState {
    fn new(item: QuestionItem) -> Self {
        let checked = vec![false; item.options.len()];
        Self {
            item,
            cursor: 0,
            chosen_single: None,
            checked,
            custom_editor: Editor::new(),
            note_editor: Editor::new(),
        }
    }

    pub fn has_options(&self) -> bool {
        !self.item.options.is_empty()
    }

    pub fn other_index(&self) -> Option<usize> {
        (self.has_options() && self.item.allow_freeform).then_some(self.item.options.len())
    }

    pub fn next_button_index(&self) -> Option<usize> {
        self.item
            .allow_multiple
            .then_some(self.item.options.len() + usize::from(self.item.allow_freeform))
    }

    pub fn choice_count(&self) -> usize {
        if self.item.options.is_empty() {
            0
        } else {
            self.item.options.len() + usize::from(self.item.allow_freeform)
        }
    }

    pub fn row_count(&self) -> usize {
        if self.item.options.is_empty() {
            0
        } else {
            self.choice_count() + usize::from(self.item.allow_multiple)
        }
    }

    pub fn is_next_focused(&self) -> bool {
        self.next_button_index() == Some(self.cursor)
    }

    pub fn trimmed_custom(&self) -> Option<String> {
        let text = self.custom_editor.text();
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }

    pub fn trimmed_note(&self) -> Option<String> {
        let text = self.note_editor.text();
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }

    pub fn is_option_checked(&self, index: usize) -> bool {
        if index < self.item.options.len() {
            self.checked.get(index).copied().unwrap_or(false)
        } else if self.other_index() == Some(index) {
            self.trimmed_custom().is_some()
        } else {
            false
        }
    }

    pub fn checked_count(&self) -> usize {
        self.checked.iter().filter(|&&marked| marked).count()
            + usize::from(self.item.allow_freeform && self.trimmed_custom().is_some())
    }

    pub fn selected_answer_items(&self) -> Vec<String> {
        if self.item.options.is_empty() {
            return self.trimmed_custom().into_iter().collect();
        }
        if self.item.allow_multiple {
            let mut items: Vec<String> = self
                .item
                .options
                .iter()
                .zip(&self.checked)
                .filter(|&(_, &marked)| marked)
                .map(|(option, _)| option.label.clone())
                .collect();
            if self.item.allow_freeform
                && let Some(custom) = self.trimmed_custom()
            {
                items.push(custom);
            }
            return items;
        }
        match self.chosen_single {
            Some(index) if index < self.item.options.len() => {
                vec![self.item.options[index].label.clone()]
            }
            Some(index) if self.other_index() == Some(index) => {
                self.trimmed_custom().into_iter().collect()
            }
            _ => Vec::new(),
        }
    }

    pub fn is_answered(&self) -> bool {
        !self.selected_answer_items().is_empty()
    }

    pub fn formatted_base_answer(&self) -> Option<String> {
        let items = self.selected_answer_items();
        if items.is_empty() {
            return None;
        }
        if items.len() == 1 {
            Some(items.into_iter().next().unwrap_or_default())
        } else {
            Some(
                items
                    .iter()
                    .map(|item| format!("- {item}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        }
    }

    pub fn formatted_single_question_reply(&self) -> Option<String> {
        let base = self.formatted_base_answer()?;
        Some(match self.trimmed_note() {
            Some(note) => format!("{base}\nNote: {note}"),
            None => base,
        })
    }

    pub fn tab_label(&self, index: usize) -> String {
        self.item
            .header
            .clone()
            .unwrap_or_else(|| format!("Q{}", index + 1))
    }
}

pub struct QuestionView {
    pub items: Vec<QuestionEntryState>,
    pub current: usize,
    pub review_selected: usize,
    pub focus: QuestionFocus,
    pub validation_message: Option<String>,
    pub scroll: usize,
    pub scroll_to_selection: bool,
}

impl QuestionView {
    pub fn new(prompt: &QuestionPrompt) -> Self {
        let raw_items = if prompt.questions.is_empty() {
            vec![QuestionItem {
                question: prompt.question.clone(),
                header: None,
                options: prompt.options.clone(),
                allow_freeform: prompt.allow_freeform,
                allow_multiple: prompt.allow_multiple,
            }]
        } else {
            prompt.questions.clone()
        };
        let items: Vec<QuestionEntryState> =
            raw_items.into_iter().map(QuestionEntryState::new).collect();
        let focus = if items.first().is_some_and(|entry| !entry.has_options()) {
            QuestionFocus::CustomAnswer
        } else {
            QuestionFocus::Options
        };
        Self {
            items,
            current: 0,
            review_selected: 0,
            focus,
            validation_message: None,
            scroll: 0,
            scroll_to_selection: false,
        }
    }

    pub fn hide_submit_tab(&self) -> bool {
        self.items.len() == 1 && !self.items[0].item.allow_multiple
    }

    pub fn is_in_review(&self) -> bool {
        !self.hide_submit_tab() && self.current >= self.items.len()
    }

    pub fn current_entry(&self) -> Option<&QuestionEntryState> {
        (!self.is_in_review())
            .then(|| self.items.get(self.current))
            .flatten()
    }

    pub fn current_entry_mut(&mut self) -> Option<&mut QuestionEntryState> {
        if self.is_in_review() {
            None
        } else {
            self.items.get_mut(self.current)
        }
    }

    pub fn is_editing_text(&self) -> bool {
        !self.is_in_review() && !matches!(self.focus, QuestionFocus::Options)
    }

    pub fn all_answered(&self) -> bool {
        self.items.iter().all(QuestionEntryState::is_answered)
    }

    pub fn any_answered(&self) -> bool {
        self.items.iter().any(QuestionEntryState::is_answered)
    }

    pub fn tab_count(&self) -> usize {
        if self.hide_submit_tab() {
            1
        } else {
            self.items.len() + 1
        }
    }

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
        let count = entry.row_count();
        if index >= count {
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
                let cursor = self.current_entry().map(|entry| entry.cursor).unwrap_or(0);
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
            .map(QuestionEntryState::choice_count)
            .unwrap_or(0);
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

    pub fn toggle_custom_answer(&mut self) {
        if self.is_in_review() {
            return;
        }
        let can_custom = self
            .current_entry()
            .is_some_and(|entry| entry.item.allow_freeform && entry.has_options());
        if !can_custom {
            if !self.hide_submit_tab() {
                self.next_tab();
            }
            return;
        }
        match self.focus {
            QuestionFocus::CustomAnswer => {
                self.focus = QuestionFocus::Options;
                self.validation_message = None;
            }
            QuestionFocus::Options | QuestionFocus::Note => self.enter_custom_answer(),
        }
    }

    pub fn open_note(&mut self) {
        if self.is_in_review() {
            return;
        }
        if self.current_entry().is_some_and(QuestionEntryState::has_options) {
            self.focus = QuestionFocus::Note;
            self.validation_message = None;
        }
    }

    pub fn close_note(&mut self) {
        if self.current_entry().is_some_and(QuestionEntryState::has_options) {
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

    pub fn clear_input(&mut self) {
        if let Some(editor) = self.active_editor_mut() {
            editor.clear();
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
        if entry.item.allow_multiple {
            return false;
        }
        if !self.hide_submit_tab() {
            return false;
        }
        index < entry.item.options.len()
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
        if self.items.len() == 1 {
            return self.items[0]
                .formatted_single_question_reply()
                .unwrap_or_default();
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
                    Some(answer) => {
                        block.push_str(&format!("A: {answer}"));
                    }
                    None => {
                        block.push_str(&format!("A: {unanswered}"));
                    }
                }
                if let Some(note) = entry.trimmed_note() {
                    block.push_str(&format!("\nNote: {note}"));
                }
                block
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}
