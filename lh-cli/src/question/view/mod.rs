mod actions;
mod entry;

pub use entry::QuestionEntryState;

use lh_core::api::tools::{QuestionAnswer, QuestionPrompt};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestionFocus {
    Options,
    CustomAnswer,
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuestionInputOutcome {
    Pending,
    NotHandled,
    Answer(QuestionAnswer),
}

pub struct QuestionView {
    pub items: Vec<QuestionEntryState>,
    pub current: usize,
    pub review_selected: usize,
    pub focus: QuestionFocus,
    pub validation_message: Option<String>,
    pub scroll: usize,
    pub scroll_to_selection: bool,
    discard_asked: bool,
}

impl QuestionView {
    pub fn new(prompt: &QuestionPrompt) -> Self {
        let items: Vec<QuestionEntryState> = prompt
            .questions
            .iter()
            .cloned()
            .map(QuestionEntryState::new)
            .collect();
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
            discard_asked: false,
        }
    }

    pub fn hide_submit_tab(&self) -> bool {
        self.items.len() == 1
            && self
                .items
                .first()
                .is_some_and(|entry| !entry.item.allow_multiple)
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

    pub fn has_begun_text(&self) -> bool {
        self.current_entry().is_some_and(|entry| match self.focus {
            QuestionFocus::Options => false,
            QuestionFocus::CustomAnswer => !entry.custom_editor.is_empty(),
            QuestionFocus::Note => !entry.note_editor.is_empty(),
        })
    }

    pub fn can_switch_question(&self) -> bool {
        let answers_in_text_only = self.focus == QuestionFocus::CustomAnswer
            && self
                .current_entry()
                .is_some_and(|entry| !entry.has_options());
        !self.hide_submit_tab() && (!self.is_editing_text() || answers_in_text_only)
    }

    pub fn all_answered(&self) -> bool {
        self.items.iter().all(QuestionEntryState::is_answered)
    }

    pub fn any_answered(&self) -> bool {
        self.items.iter().any(QuestionEntryState::is_answered)
    }

    pub fn shown_question(&self) -> &str {
        self.current_entry()
            .or_else(|| self.items.first())
            .map_or("", |entry| entry.item.question.as_str())
    }

    pub fn tab_count(&self) -> usize {
        if self.hide_submit_tab() {
            1
        } else {
            self.items.len() + 1
        }
    }
}
