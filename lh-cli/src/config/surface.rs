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
    ConfirmRevoke(GrantEntry),
}

#[derive(Clone, Debug)]
pub enum ConfigOutcome {
    None,
    Write { key: String, value: String, scope: WriteScope },
    Reset { key: String, scope: WriteScope },
    Revoke(GrantEntry),
    Close,
}

pub struct ConfigSurface {
    pub view: ConfigView,
    pub target_scope: WriteScope,
    pub keys: Vec<KeyRow>,
    pub key_selection: Selection,
    pub grants: Vec<GrantEntry>,
    pub grant_selection: Selection,
    pub edit: Option<ConfigEdit>,
    pub message: Option<String>,
    pub message_is_error: bool,
    pub sandbox_range: Option<Vec<String>>,
}

impl ConfigSurface {
    pub fn new(
        keys: Vec<KeyRow>,
        grants: Vec<GrantEntry>,
        sandbox_range: Option<Vec<String>>,
        target_scope: WriteScope,
    ) -> Self {
        let key_labels = format_key_labels(&keys);
        let grant_labels = format_grant_labels(&grants);
        Self {
            view: ConfigView::Keys,
            target_scope,
            keys,
            key_selection: Selection::new(key_labels),
            grants,
            grant_selection: Selection::new(grant_labels),
            edit: None,
            message: None,
            message_is_error: false,
            sandbox_range,
        }
    }

    pub fn refresh(
        &mut self,
        keys: Vec<KeyRow>,
        grants: Vec<GrantEntry>,
        sandbox_range: Option<Vec<String>>,
    ) {
        let key_filter = self.key_selection.filter().to_owned();
        let key_pos = self.key_selection.selected_position();
        let grant_filter = self.grant_selection.filter().to_owned();
        let grant_pos = self.grant_selection.selected_position();

        self.key_selection = Selection::new(format_key_labels(&keys));
        if !key_filter.is_empty() {
            self.key_selection.set_filter(&key_filter);
        }
        self.key_selection.select_position(key_pos);

        self.grant_selection = Selection::new(format_grant_labels(&grants));
        if !grant_filter.is_empty() {
            self.grant_selection.set_filter(&grant_filter);
        }
        self.grant_selection.select_position(grant_pos);

        self.keys = keys;
        self.grants = grants;
        self.sandbox_range = sandbox_range;
    }

    pub fn switch_view(&mut self) {
        self.view = match self.view {
            ConfigView::Keys => ConfigView::Grants,
            ConfigView::Grants => ConfigView::Keys,
        };
    }

    pub fn toggle_scope(&mut self) {
        self.target_scope = match self.target_scope {
            WriteScope::Project => WriteScope::Global,
            WriteScope::Global => WriteScope::Project,
        };
    }

    pub fn move_up(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::Choice { selection, .. }) => selection.move_up(),
            Some(_) => {}
            None => match self.view {
                ConfigView::Keys => self.key_selection.move_up(),
                ConfigView::Grants => self.grant_selection.move_up(),
            },
        }
    }

    pub fn move_down(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::Choice { selection, .. }) => selection.move_down(),
            Some(_) => {}
            None => match self.view {
                ConfigView::Keys => self.key_selection.move_down(),
                ConfigView::Grants => self.grant_selection.move_down(),
            },
        }
    }

    pub fn move_page_up(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::Choice { selection, .. }) => selection.move_page_up(8),
            Some(_) => {}
            None => match self.view {
                ConfigView::Keys => self.key_selection.move_page_up(8),
                ConfigView::Grants => self.grant_selection.move_page_up(8),
            },
        }
    }

    pub fn move_page_down(&mut self) {
        match &mut self.edit {
            Some(ConfigEdit::Choice { selection, .. }) => selection.move_page_down(8),
            Some(_) => {}
            None => match self.view {
                ConfigView::Keys => self.key_selection.move_page_down(8),
                ConfigView::Grants => self.grant_selection.move_page_down(8),
            },
        }
    }

    pub fn filter_input(&mut self, text: &str) {
        let selection = match self.view {
            ConfigView::Keys => &mut self.key_selection,
            ConfigView::Grants => &mut self.grant_selection,
        };
        let mut filter = selection.filter().to_owned();
        filter.push_str(text);
        selection.set_filter(&filter);
    }

    pub fn filter_backspace(&mut self) {
        let selection = match self.view {
            ConfigView::Keys => &mut self.key_selection,
            ConfigView::Grants => &mut self.grant_selection,
        };
        let mut filter = selection.filter().to_owned();
        filter.pop();
        selection.set_filter(&filter);
    }

    pub fn start_edit(&mut self) {
        if self.view != ConfigView::Keys {
            return;
        }
        if let Some(index) = self.key_selection.selected_index() {
            let key = self.keys[index].name.clone();
            if key == ADD_KEY_ROW {
                self.edit = Some(ConfigEdit::NewKey {
                    editor: Editor::new(),
                });
            } else if let Some(options) = &self.keys[index].options
                && !options.is_empty()
            {
                let mut selection = Selection::new(options.clone());
                if let Some(position) = options
                    .iter()
                    .position(|item| item == &self.keys[index].value)
                {
                    selection.select_position(position);
                }
                self.edit = Some(ConfigEdit::Choice { key, selection });
            } else {
                let mut editor = Editor::new();
                editor.set_text(&self.keys[index].value);
                self.edit = Some(ConfigEdit::Value { key, editor });
            }
        }
    }

    pub fn reset_selected(&mut self) -> ConfigOutcome {
        if self.view != ConfigView::Keys || self.edit.is_some() {
            return ConfigOutcome::None;
        }
        let Some(index) = self.key_selection.selected_index() else {
            return ConfigOutcome::None;
        };
        let key = self.keys[index].name.clone();
        if key == ADD_KEY_ROW {
            return ConfigOutcome::None;
        }
        ConfigOutcome::Reset {
            key,
            scope: self.target_scope,
        }
    }

    pub fn request_revoke_selected(&mut self) {
        if self.view != ConfigView::Grants || self.edit.is_some() {
            return;
        }
        if let Some(index) = self.grant_selection.selected_index()
            && let Some(entry) = self.grants.get(index)
        {
            self.edit = Some(ConfigEdit::ConfirmRevoke(entry.clone()));
        }
    }

    pub fn edit_input(&mut self, text: &str) {
        match &mut self.edit {
            Some(ConfigEdit::NewKey { editor }) | Some(ConfigEdit::Value { editor, .. }) => {
                editor.insert(&text.replace(['\r', '\n'], ""));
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

    pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        match &mut self.edit {
            Some(ConfigEdit::NewKey { editor }) | Some(ConfigEdit::Value { editor, .. }) => {
                Some(editor)
            }
            _ => None,
        }
    }

    pub fn confirm_edit(&mut self) -> ConfigOutcome {
        match self.edit.take() {
            Some(ConfigEdit::NewKey { editor }) => {
                let key = editor.text().trim().to_owned();
                if key.is_empty() {
                    return ConfigOutcome::None;
                }
                self.edit = Some(ConfigEdit::Value {
                    key,
                    editor: Editor::new(),
                });
                ConfigOutcome::None
            }
            Some(ConfigEdit::Value { key, editor }) => ConfigOutcome::Write {
                key,
                value: editor.text(),
                scope: self.target_scope,
            },
            Some(ConfigEdit::Choice { key, selection }) => {
                let Some(value) = selection.selected_item().map(str::to_owned) else {
                    self.edit = Some(ConfigEdit::Choice { key, selection });
                    return ConfigOutcome::None;
                };
                ConfigOutcome::Write {
                    key,
                    value,
                    scope: self.target_scope,
                }
            }
            Some(ConfigEdit::ConfirmRevoke(entry)) => ConfigOutcome::Revoke(entry),
            None => ConfigOutcome::None,
        }
    }

    pub fn cancel(&mut self) -> ConfigOutcome {
        if self.edit.take().is_some() {
            ConfigOutcome::None
        } else {
            ConfigOutcome::Close
        }
    }
}

fn format_key_labels(keys: &[KeyRow]) -> Vec<String> {
    keys.iter()
        .map(|row| {
            if row.name == ADD_KEY_ROW {
                ADD_KEY_ROW.to_owned()
            } else {
                let source = row
                    .source
                    .map(|scope| scope.as_str())
                    .unwrap_or("default");
                format!("{} = {} ({source})", row.name, row.value)
            }
        })
        .collect()
}

fn format_grant_labels(grants: &[GrantEntry]) -> Vec<String> {
    grants
        .iter()
        .map(|entry| {
            format!(
                "[{}] {}",
                super::grants::scope_label(entry.scope),
                entry.label
            )
        })
        .collect()
}
