use lh_core::{DeepResearchToolSelection, WireProtocol, WriteScope};

use super::{
    key_catalog::wire_protocol_options,
    model::{ConfigEdit, ConfigItemAction, ConfigOutcome, ConfigPageId, ConfigPane, ConfigRoute},
    surface::{ConfigSurface, page_index},
};
use crate::{
    composer::Editor,
    models::{ModelEffortCommit, ModelSlot, format_effort},
    selection::Selection,
};

impl ConfigSurface {
    pub fn sync_filter(&mut self) {
        self.editor_scroll = None;
        match &mut self.edit {
            Some(ConfigEdit::Choice {
                selection,
                filter_editor,
                ..
            })
            | Some(ConfigEdit::ModelProtocolChoice {
                selection,
                filter_editor,
                ..
            }) => {
                selection.set_filter(&filter_editor.text());
            }
            Some(ConfigEdit::ModelEffort(picker)) => {
                if picker.numeric_mode {
                    picker.sync_effort_from_editor();
                } else {
                    picker.sync_filter();
                    self.model_list_scroll = None;
                }
            }
            _ => {}
        }
    }

    pub fn activate_selected(&mut self) -> ConfigOutcome {
        self.message = None;
        self.message_is_error = false;
        if self.pane == ConfigPane::Rail {
            self.focus_body();
            return ConfigOutcome::None;
        }
        let Some(item) = self.selected_item().cloned() else {
            return ConfigOutcome::None;
        };
        self.execute_action(item.action)
    }

    pub fn toggle_selected_space(&mut self) -> ConfigOutcome {
        if self.edit.is_some() || self.pane == ConfigPane::Rail {
            return ConfigOutcome::None;
        }
        let Some(item) = self.selected_item().cloned() else {
            return ConfigOutcome::None;
        };
        let action = item.space_action.unwrap_or(item.action);
        match action {
            ConfigItemAction::ToggleBool { .. } | ConfigItemAction::ToggleToolInList { .. } => {
                self.execute_action(action)
            }
            _ => ConfigOutcome::None,
        }
    }

    fn execute_action(&mut self, action: ConfigItemAction) -> ConfigOutcome {
        match action {
            ConfigItemAction::SectionHeader | ConfigItemAction::InfoOnly => ConfigOutcome::None,
            ConfigItemAction::OpenPage(page) => {
                self.route = ConfigRoute::Page(page);
                self.rail_index = page_index(page);
                self.pane = ConfigPane::Body;
                self.reset_scroll_offsets();
                self.rebuild_items(0);
                ConfigOutcome::None
            }
            ConfigItemAction::OpenExtension(name) => {
                self.route = ConfigRoute::Extension(name);
                self.pane = ConfigPane::Body;
                self.reset_scroll_offsets();
                self.rebuild_items(0);
                ConfigOutcome::None
            }
            ConfigItemAction::ConnectProvider => ConfigOutcome::OpenLogin,
            ConfigItemAction::ToggleBool { key, current } => ConfigOutcome::Write {
                key,
                value: if current { "false" } else { "true" }.to_owned(),
                scope: self.target_scope,
            },
            ConfigItemAction::PickChoice {
                key,
                label,
                options,
            } => {
                let current_val = self.key_value(&key);
                let mut selection = Selection::new(options.clone());
                if let Some(pos) = options.iter().position(|opt| opt == &current_val) {
                    selection.select_position(pos);
                }
                self.edit = Some(ConfigEdit::Choice {
                    key,
                    label,
                    selection,
                    filter_editor: Editor::new(),
                });
                ConfigOutcome::None
            }
            ConfigItemAction::PickModelSlot(slot) => ConfigOutcome::OpenModelSlot {
                slot,
                scope: self.target_scope,
            },
            ConfigItemAction::PickModelProtocol { model_ref, current } => {
                let options = wire_protocol_options();
                let mut selection = Selection::new(options.clone());
                if let Some(pos) = options.iter().position(|opt| opt == current.as_str()) {
                    selection.select_position(pos);
                }
                self.edit = Some(ConfigEdit::ModelProtocolChoice {
                    model_ref,
                    selection,
                    filter_editor: Editor::new(),
                });
                ConfigOutcome::None
            }
            ConfigItemAction::AddModelProtocolOverride => {
                let mut editor = Editor::new();
                let current_primary = self.key_value("model");
                if !current_primary.trim().is_empty() {
                    editor.set_text(current_primary.trim());
                }
                self.edit = Some(ConfigEdit::NewModelProtocol { editor });
                ConfigOutcome::None
            }
            ConfigItemAction::EditText { key, label } => {
                let mut editor = Editor::new();
                editor.set_text(&self.key_value(&key));
                self.edit = Some(ConfigEdit::Value { key, label, editor });
                ConfigOutcome::None
            }
            ConfigItemAction::ToggleToolInList {
                key,
                tool_name,
                enabled,
            } => {
                let available = if key == "deep_research.search_tools" {
                    &self.snapshot.search_tools
                } else {
                    &self.snapshot.fetch_tools
                };
                let selection =
                    DeepResearchToolSelection::parse(&self.key_value(&key)).unwrap_or_default();
                let mut current = selection.into_names(|| available.clone());
                if enabled {
                    current.retain(|item| item != &tool_name);
                } else if !current.iter().any(|item| item == &tool_name) {
                    current.push(tool_name);
                }
                let value = if current.is_empty() {
                    "none".to_owned()
                } else {
                    current.join(",")
                };
                ConfigOutcome::Write {
                    key,
                    value,
                    scope: self.target_scope,
                }
            }
            ConfigItemAction::UseAllInstalled { key } => {
                let row = self.snapshot.keys.iter().find(|row| row.name == key);
                let source = row.and_then(|row| row.source);
                let inherited_custom = row
                    .and_then(|row| row.shadowed_global.as_deref())
                    .and_then(DeepResearchToolSelection::parse)
                    .is_some_and(|selection| {
                        matches!(selection, DeepResearchToolSelection::Selected(_))
                    });
                if source == Some(self.target_scope) && !inherited_custom {
                    ConfigOutcome::Reset {
                        key,
                        scope: self.target_scope,
                    }
                } else if self.target_scope == WriteScope::Project
                    && (source == Some(WriteScope::Global) || inherited_custom)
                {
                    ConfigOutcome::Write {
                        key,
                        value: "*".to_owned(),
                        scope: self.target_scope,
                    }
                } else {
                    ConfigOutcome::None
                }
            }
            ConfigItemAction::AddExtension => ConfigOutcome::OpenExtensionSetup,
            ConfigItemAction::ReloadExtensions => ConfigOutcome::ReloadExtensions,
            ConfigItemAction::RevokeGrant(entry) => {
                self.edit = Some(ConfigEdit::ConfirmRevoke(entry));
                ConfigOutcome::None
            }
            ConfigItemAction::AddCustomKey => {
                self.edit = Some(ConfigEdit::NewKey {
                    editor: Editor::new(),
                });
                ConfigOutcome::None
            }
        }
    }

    pub fn reset_selected(&mut self) -> ConfigOutcome {
        if self.edit.is_some() || self.pane == ConfigPane::Rail {
            return ConfigOutcome::None;
        }
        let Some(item) = self.selected_item().cloned() else {
            return ConfigOutcome::None;
        };
        if let ConfigItemAction::PickModelSlot(slot) = item.action {
            if slot == ModelSlot::Primary {
                return ConfigOutcome::None;
            }
            return ConfigOutcome::ResetSlot {
                slot,
                scope: self.target_scope,
            };
        }
        if let ConfigItemAction::PickModelProtocol { model_ref, .. } = item.action {
            return ConfigOutcome::ClearModelProtocol {
                model_ref,
                scope: self.target_scope,
            };
        }
        let Some(key) = item.reset_key else {
            return ConfigOutcome::None;
        };
        ConfigOutcome::Reset {
            key,
            scope: self.target_scope,
        }
    }

    pub fn edit_input(&mut self, text: &str) {
        self.editor_scroll = None;
        let cleaned = text.replace(['\r', '\n'], "");
        match &mut self.edit {
            Some(ConfigEdit::NewKey { editor })
            | Some(ConfigEdit::Value { editor, .. })
            | Some(ConfigEdit::NewModelProtocol { editor }) => {
                editor.insert(&cleaned);
            }
            Some(ConfigEdit::Choice {
                selection,
                filter_editor,
                ..
            })
            | Some(ConfigEdit::ModelProtocolChoice {
                selection,
                filter_editor,
                ..
            }) => {
                filter_editor.insert(&cleaned);
                selection.set_filter(&filter_editor.text());
            }
            Some(ConfigEdit::ModelEffort(picker)) => {
                crate::models::handle_model_effort_paste(picker, &cleaned);
                if picker.in_model_stage() {
                    self.model_list_scroll = None;
                }
            }
            _ => {}
        }
    }

    pub fn edit_backspace(&mut self) {
        self.editor_scroll = None;
        match &mut self.edit {
            Some(ConfigEdit::NewKey { editor })
            | Some(ConfigEdit::Value { editor, .. })
            | Some(ConfigEdit::NewModelProtocol { editor }) => {
                editor.backspace();
            }
            Some(ConfigEdit::Choice {
                selection,
                filter_editor,
                ..
            })
            | Some(ConfigEdit::ModelProtocolChoice {
                selection,
                filter_editor,
                ..
            }) => {
                filter_editor.backspace();
                selection.set_filter(&filter_editor.text());
            }
            Some(ConfigEdit::ModelEffort(picker)) => {
                if picker.in_effort_stage() {
                    picker.effort_backspace();
                } else {
                    picker.filter_backspace();
                    self.model_list_scroll = None;
                }
            }
            _ => {}
        }
    }

    pub fn active_editor(&self) -> Option<&Editor> {
        match &self.edit {
            Some(ConfigEdit::NewKey { editor })
            | Some(ConfigEdit::Value { editor, .. })
            | Some(ConfigEdit::NewModelProtocol { editor }) => Some(editor),
            Some(ConfigEdit::Choice { filter_editor, .. })
            | Some(ConfigEdit::ModelProtocolChoice { filter_editor, .. }) => Some(filter_editor),
            Some(ConfigEdit::ModelEffort(picker)) => {
                if picker.in_effort_stage() {
                    Some(&picker.effort_editor)
                } else {
                    Some(&picker.search_editor)
                }
            }
            Some(ConfigEdit::ConfirmRevoke(_)) => None,
            None => None,
        }
    }

    pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        match &mut self.edit {
            Some(ConfigEdit::NewKey { editor })
            | Some(ConfigEdit::Value { editor, .. })
            | Some(ConfigEdit::NewModelProtocol { editor }) => Some(editor),
            Some(ConfigEdit::Choice { filter_editor, .. })
            | Some(ConfigEdit::ModelProtocolChoice { filter_editor, .. }) => Some(filter_editor),
            Some(ConfigEdit::ModelEffort(picker)) => {
                if picker.in_effort_stage() {
                    Some(&mut picker.effort_editor)
                } else {
                    Some(&mut picker.search_editor)
                }
            }
            Some(ConfigEdit::ConfirmRevoke(_)) => None,
            None => None,
        }
    }

    pub fn confirm_edit(&mut self) -> ConfigOutcome {
        if matches!(self.edit, Some(ConfigEdit::ModelEffort(_))) {
            self.model_list_scroll = None;
        }
        match self.edit.take() {
            Some(ConfigEdit::NewKey { editor }) => {
                let key = editor.text().trim().to_owned();
                if key.is_empty() {
                    return ConfigOutcome::None;
                }
                let label = key.clone();
                self.edit = Some(ConfigEdit::Value {
                    key,
                    label,
                    editor: Editor::new(),
                });
                ConfigOutcome::None
            }
            Some(ConfigEdit::NewModelProtocol { editor }) => {
                let model_ref = editor.text().trim().to_owned();
                if model_ref.is_empty() {
                    return ConfigOutcome::None;
                }
                let options = wire_protocol_options();
                let mut selection = Selection::new(options);
                selection.select_position(1);
                self.edit = Some(ConfigEdit::ModelProtocolChoice {
                    model_ref,
                    selection,
                    filter_editor: Editor::new(),
                });
                ConfigOutcome::None
            }
            Some(ConfigEdit::ModelProtocolChoice {
                model_ref,
                selection,
                filter_editor,
            }) => {
                let Some(value) = selection.selected_item().and_then(WireProtocol::parse) else {
                    self.edit = Some(ConfigEdit::ModelProtocolChoice {
                        model_ref,
                        selection,
                        filter_editor,
                    });
                    return ConfigOutcome::None;
                };
                if value == WireProtocol::Auto {
                    ConfigOutcome::ClearModelProtocol {
                        model_ref,
                        scope: self.target_scope,
                    }
                } else {
                    ConfigOutcome::SetModelProtocol {
                        model_ref,
                        protocol: value,
                        scope: self.target_scope,
                    }
                }
            }
            Some(ConfigEdit::Value { key, editor, .. }) => ConfigOutcome::Write {
                key,
                value: editor.text(),
                scope: self.target_scope,
            },
            Some(ConfigEdit::Choice {
                key,
                label,
                selection,
                filter_editor,
            }) => {
                let Some(value) = selection.selected_item().map(str::to_owned) else {
                    self.edit = Some(ConfigEdit::Choice {
                        key,
                        label,
                        selection,
                        filter_editor,
                    });
                    return ConfigOutcome::None;
                };
                ConfigOutcome::Write {
                    key,
                    value,
                    scope: self.target_scope,
                }
            }
            Some(ConfigEdit::ModelEffort(mut picker)) => {
                if picker.advance_to_effort_for_commit() {
                    self.edit = Some(ConfigEdit::ModelEffort(picker));
                    return ConfigOutcome::None;
                }
                match picker.commit() {
                    Some(ModelEffortCommit::Inherit { slot }) => ConfigOutcome::ResetSlot {
                        slot,
                        scope: picker.scope,
                    },
                    Some(ModelEffortCommit::Set {
                        slot,
                        model,
                        effort,
                        ..
                    }) => ConfigOutcome::WriteMany {
                        entries: vec![
                            (slot.model_key().to_owned(), model),
                            (slot.effort_key().to_owned(), format_effort(effort)),
                        ],
                        scope: picker.scope,
                    },
                    None => {
                        self.edit = Some(ConfigEdit::ModelEffort(picker));
                        ConfigOutcome::None
                    }
                }
            }
            Some(ConfigEdit::ConfirmRevoke(entry)) => ConfigOutcome::Revoke(entry),
            None => ConfigOutcome::None,
        }
    }

    pub fn cancel(&mut self) -> ConfigOutcome {
        self.cancel_with_split(false)
    }

    pub fn cancel_with_split(&mut self, is_split: bool) -> ConfigOutcome {
        if matches!(self.edit, Some(ConfigEdit::ModelEffort(_))) {
            self.model_list_scroll = None;
        }
        if self.edit.take().is_some() {
            return ConfigOutcome::None;
        }
        match &self.route {
            ConfigRoute::Extension(_) => {
                self.route = ConfigRoute::Page(ConfigPageId::Extensions);
                self.pane = ConfigPane::Body;
                self.reset_scroll_offsets();
                self.rebuild_items(0);
                ConfigOutcome::None
            }
            ConfigRoute::Page(page) => {
                if self.onboarding_entry_page == Some(*page) {
                    return ConfigOutcome::Close;
                }
                if is_split {
                    if self.pane == ConfigPane::Body {
                        self.pane = ConfigPane::Rail;
                        ConfigOutcome::None
                    } else {
                        ConfigOutcome::Close
                    }
                } else {
                    self.route = ConfigRoute::Hub;
                    self.pane = ConfigPane::Rail;
                    self.reset_scroll_offsets();
                    self.rebuild_items(0);
                    self.sync_hub_selection_to_rail();
                    ConfigOutcome::None
                }
            }
            ConfigRoute::Hub => ConfigOutcome::Close,
        }
    }
}
