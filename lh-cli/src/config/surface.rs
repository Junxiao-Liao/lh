//! The `/config` surface state: browse configuration keys and grants, edit a
//! value, choose the write scope on the first write, and revoke a grant. Pure
//! state; the app executes the resulting outcomes against the core stores.

use lh_core::WriteScope;

use super::grants::GrantEntry;
use crate::{composer::Editor, selection::Selection};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigView {
    Keys,
    Grants,
}

#[derive(Clone, Debug)]
pub struct KeyRow {
    pub name: String,
    pub value: String,
    pub source: Option<WriteScope>,
    pub options: Option<Vec<String>>,
}

pub const ADD_KEY_ROW: &str = "+ add key";

#[derive(Clone, Debug)]
pub enum ConfigEdit {
    NewKey { editor: Editor },
    Value { key: String, editor: Editor },
    Choice { key: String, selection: Selection },
    Scope { key: String, value: String, selection: Selection },
}

#[derive(Clone, Debug)]
pub enum ConfigOutcome {
    None,
    Write { key: String, value: String, scope: WriteScope },
    Revoke(GrantEntry),
    Close,
}

pub struct ConfigSurface {
    pub view: ConfigView,
    pub keys: Vec<KeyRow>,
    pub key_selection: Selection,
    pub grants: Vec<GrantEntry>,
    pub grant_selection: Selection,
    pub edit: Option<ConfigEdit>,
    pub message: Option<String>,
    pub sandbox_range: Option<Vec<String>>,
}

impl ConfigSurface {
    pub fn new(keys: Vec<KeyRow>, grants: Vec<GrantEntry>, sandbox_range: Option<Vec<String>>) -> Self {
        let key_labels = keys.iter().map(|row| row.name.clone()).collect();
        let grant_labels = grants
            .iter()
            .map(|entry| format!("[{}] {}", super::grants::scope_label(entry.scope), entry.label))
            .collect();
        Self {
            view: ConfigView::Keys,
            keys,
            key_selection: Selection::new(key_labels),
            grants,
            grant_selection: Selection::new(grant_labels),
            edit: None,
            message: None,
            sandbox_range,
        }
    }

    pub fn switch_view(&mut self) {
        self.view = match self.view {
            ConfigView::Keys => ConfigView::Grants,
            ConfigView::Grants => ConfigView::Keys,
        };
    }

    pub fn move_up(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::Choice { selection, .. })
            | Some(ConfigEdit::Scope { selection, .. }) => selection.move_up(),
            _ => match self.view {
                ConfigView::Keys => self.key_selection.move_up(),
                ConfigView::Grants => self.grant_selection.move_up(),
            },
        }
    }

    pub fn move_down(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::Choice { selection, .. })
            | Some(ConfigEdit::Scope { selection, .. }) => selection.move_down(),
            _ => match self.view {
                ConfigView::Keys => self.key_selection.move_down(),
                ConfigView::Grants => self.grant_selection.move_down(),
            },
        }
    }

    pub fn start_edit(&mut self) {
        if self.view != ConfigView::Keys {
            return;
        }
        if let Some(index) = self.key_selection.selected_index() {
            let key = self.keys[index].name.clone();
            if key == ADD_KEY_ROW {
                self.edit = Some(ConfigEdit::NewKey { editor: Editor::new() });
            } else if let Some(options) = &self.keys[index].options
                && !options.is_empty()
            {
                let mut selection = Selection::new(options.clone());
                if let Some(position) = options.iter().position(|item| item == &self.keys[index].value) {
                    for _ in 0..position {
                        selection.move_down();
                    }
                }
                self.edit = Some(ConfigEdit::Choice { key, selection });
            } else {
                let mut editor = Editor::new();
                editor.set_text(&self.keys[index].value);
                self.edit = Some(ConfigEdit::Value { key, editor });
            }
        }
    }

    pub fn edit_input(&mut self, text: &str) {
        match &mut self.edit {
            Some(ConfigEdit::NewKey { editor }) | Some(ConfigEdit::Value { editor, .. }) => {
                editor.insert(text);
            }
            Some(ConfigEdit::Choice { selection, .. }) => {
                let mut filter = selection.filter().to_owned();
                filter.push_str(text);
                selection.set_filter(&filter);
            }
            _ => {}
        }
    }

    pub fn edit_backspace(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::NewKey { editor }) | Some(ConfigEdit::Value { editor, .. }) => {
                editor.backspace();
            }
            Some(ConfigEdit::Choice { selection, .. }) => {
                let mut filter = selection.filter().to_owned();
                filter.pop();
                selection.set_filter(&filter);
            }
            _ => {}
        }
    }

    pub fn confirm_value(&mut self, remembered: Option<WriteScope>) -> ConfigOutcome {
        let (key, value) = match self.edit.take() {
            Some(ConfigEdit::NewKey { editor }) => {
                let key = editor.text().trim().to_owned();
                if key.is_empty() {
                    return ConfigOutcome::None;
                }
                self.edit = Some(ConfigEdit::Value {
                    key,
                    editor: Editor::new(),
                });
                return ConfigOutcome::None;
            }
            Some(ConfigEdit::Value { key, editor }) => (key, editor.text()),
            Some(ConfigEdit::Choice { key, selection }) => {
                let Some(value) = selection.selected_item().map(str::to_owned) else {
                    self.edit = Some(ConfigEdit::Choice { key, selection });
                    return ConfigOutcome::None;
                };
                (key, value)
            }
            _ => return ConfigOutcome::None,
        };
        match remembered {
            Some(scope) => ConfigOutcome::Write { key, value, scope },
            None => {
                let selection = Selection::new(vec!["project".to_owned(), "global".to_owned()]);
                self.edit = Some(ConfigEdit::Scope { key, value, selection });
                ConfigOutcome::None
            }
        }
    }

    pub fn confirm_scope(&mut self) -> ConfigOutcome {
        let Some(ConfigEdit::Scope { key, value, selection }) = self.edit.take() else {
            return ConfigOutcome::None;
        };
        let scope = match selection.selected_index() {
            Some(0) => WriteScope::Project,
            _ => WriteScope::Global,
        };
        ConfigOutcome::Write { key, value, scope }
    }

    pub fn revoke_selected(&mut self) -> ConfigOutcome {
        if self.view != ConfigView::Grants {
            return ConfigOutcome::None;
        }
        match self.grant_selection.selected_index() {
            Some(index) => ConfigOutcome::Revoke(self.grants[index].clone()),
            None => ConfigOutcome::None,
        }
    }

    /// Esc: close an edit first, then the surface.
    pub fn cancel(&mut self) -> ConfigOutcome {
        if self.edit.take().is_some() {
            ConfigOutcome::None
        } else {
            ConfigOutcome::Close
        }
    }
}