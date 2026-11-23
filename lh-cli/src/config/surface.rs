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
}

/// The sentinel row that opens the new-key flow; never a writable key.
pub const ADD_KEY_ROW: &str = "+ add key";

#[derive(Clone, Debug)]
pub enum ConfigEdit {
    NewKey { editor: Editor },
    Value { key: String, editor: Editor },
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
            Some(ConfigEdit::Scope { selection, .. }) => selection.move_up(),
            _ => match self.view {
                ConfigView::Keys => self.key_selection.move_up(),
                ConfigView::Grants => self.grant_selection.move_up(),
            },
        }
    }

    pub fn move_down(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::Scope { selection, .. }) => selection.move_down(),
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
            let mut editor = Editor::new();
            if key == ADD_KEY_ROW {
                self.edit = Some(ConfigEdit::NewKey { editor });
            } else {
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
            _ => {}
        }
    }

    pub fn edit_backspace(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::NewKey { editor }) | Some(ConfigEdit::Value { editor, .. }) => {
                editor.backspace();
            }
            _ => {}
        }
    }

    /// Confirms the edited value. With a remembered scope it writes directly;
    /// otherwise it opens the project/global scope selection.
    pub fn confirm_value(&mut self, remembered: Option<WriteScope>) -> ConfigOutcome {
        let (key, editor) = match self.edit.take() {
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
            Some(ConfigEdit::Value { key, editor }) => (key, editor),
            _ => return ConfigOutcome::None,
        };
        let value = editor.text();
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