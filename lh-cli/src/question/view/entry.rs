use lh_core::api::tools::QuestionItem;
use rust_i18n::t;

use crate::{
    composer::Editor,
    question::strings::{REPLY_WITH_NOTE, TAB_FALLBACK},
};

pub struct QuestionEntryState {
    pub item: QuestionItem,
    pub cursor: usize,
    pub chosen_single: Option<usize>,
    pub checked: Vec<bool>,
    pub custom_editor: Editor,
    pub note_editor: Editor,
}

impl QuestionEntryState {
    pub(super) fn new(item: QuestionItem) -> Self {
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
            Some(index) if self.other_index() == Some(index) => {
                self.trimmed_custom().into_iter().collect()
            }
            Some(index) => self
                .item
                .options
                .get(index)
                .map(|option| option.label.clone())
                .into_iter()
                .collect(),
            _ => Vec::new(),
        }
    }

    pub fn has_input(&self) -> bool {
        self.chosen_single.is_some()
            || self.checked.contains(&true)
            || self.trimmed_custom().is_some()
            || self.trimmed_note().is_some()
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
            Some(note) => {
                t!(REPLY_WITH_NOTE, base = base.as_str(), note = note.as_str()).to_string()
            }
            None => base,
        })
    }

    pub fn tab_label(&self, index: usize) -> String {
        self.item
            .header
            .clone()
            .unwrap_or_else(|| t!(TAB_FALLBACK, index = (index + 1).to_string()).to_string())
    }
}
