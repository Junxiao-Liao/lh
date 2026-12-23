use lh_core::api::config::WriteScope;
use lh_core::api::deep_research::DeepResearchToolSelection;
use lh_core::api::models::WireProtocol;

use super::{
    key_catalog::wire_protocol_options,
    model::{ConfigEdit, ConfigItemAction, ConfigOutcome, ConfigPane, ConfigRoute},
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
            Some(ConfigEdit::ModelProtocolChoice {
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
            ConfigItemAction::ToggleBool { .. }
            | ConfigItemAction::ToggleToolInList { .. }
            | ConfigItemAction::ToggleExtensionEnabled { .. }
            | ConfigItemAction::PickChoice { .. } => self.execute_action(action),
            _ => ConfigOutcome::None,
        }
    }

    fn execute_action(&mut self, action: ConfigItemAction) -> ConfigOutcome {
        match action {
            ConfigItemAction::SectionHeader
            | ConfigItemAction::InfoOnly
            | ConfigItemAction::SelectOnly => ConfigOutcome::None,
            ConfigItemAction::OpenPage(page) => {
                self.route = ConfigRoute::Page(page);
                self.rail_index = page_index(page);
                self.pane = ConfigPane::Body;
                self.reset_scroll_offsets();
                self.rebuild_items(0);
                ConfigOutcome::None
            }
            ConfigItemAction::ToggleBool { key, current } => ConfigOutcome::Write {
                key,
                value: if current { "false" } else { "true" }.to_owned(),
                scope: self.target_scope,
            },
            ConfigItemAction::PickChoice { key, options, .. } => {
                self.open_inline_choice(key, options);
                ConfigOutcome::None
            }
            ConfigItemAction::PickModelSlot(slot) => ConfigOutcome::OpenModelSlot {
                slot,
                scope: self.target_scope,
            },
            ConfigItemAction::PickModelProtocol { model_ref, current } => {
                self.open_inline_model_protocol_choice(model_ref, current);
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
            ConfigItemAction::UseAllInstalled { key } => self.use_all_installed_outcome(&key),
            ConfigItemAction::AddExtension => ConfigOutcome::OpenExtensionSetup,
            ConfigItemAction::OpenExtensionConfig(name) => {
                let Some(ext) = self
                    .snapshot
                    .extensions
                    .iter()
                    .find(|ext| ext.name == name)
                else {
                    return ConfigOutcome::None;
                };
                let drawer = super::extension_drawer::ExtensionDrawerState::from_summary(
                    ext,
                    self.target_scope,
                );
                self.editor_scroll = None;
                self.edit = Some(ConfigEdit::ExtensionDrawer(Box::new(drawer)));
                ConfigOutcome::None
            }
            ConfigItemAction::ToggleExtensionEnabled { name, current } => {
                let Some(ext) = self
                    .snapshot
                    .extensions
                    .iter()
                    .find(|ext| ext.name == name)
                else {
                    return ConfigOutcome::None;
                };
                let target_enabled = !current;
                if target_enabled && !ext.validation_issues.is_empty() {
                    let mut drawer = super::extension_drawer::ExtensionDrawerState::from_summary(
                        ext,
                        self.target_scope,
                    );
                    drawer.enabled = true;
                    drawer.refresh_validation_note();
                    self.editor_scroll = None;
                    self.edit = Some(ConfigEdit::ExtensionDrawer(Box::new(drawer)));
                    return ConfigOutcome::None;
                }
                ConfigOutcome::ApplyExtensionConfig(super::extension_drawer::ExtensionConfigApply {
                    name: ext.name.clone(),
                    scope: self.target_scope,
                    source_kind: ext.activation_source(),
                    enabled: target_enabled,
                    write_enabled: true,
                    config_changes: Vec::new(),
                    secret_changes: Vec::new(),
                    validation_warning: None,
                })
            }
            ConfigItemAction::RevokeGrant(entry) => {
                self.edit = Some(ConfigEdit::ConfirmRevoke(entry));
                ConfigOutcome::None
            }
        }
    }

    pub(super) fn use_all_installed_outcome(&self, key: &str) -> ConfigOutcome {
        let row = self.snapshot.keys.iter().find(|row| row.name == key);
        let source = row.and_then(|row| row.source);
        let inherited_custom = row
            .and_then(|row| row.shadowed_global.as_deref())
            .and_then(DeepResearchToolSelection::parse)
            .is_some_and(|selection| matches!(selection, DeepResearchToolSelection::Selected(_)));
        if source == Some(self.target_scope) && !inherited_custom {
            ConfigOutcome::Reset {
                key: key.to_owned(),
                scope: self.target_scope,
            }
        } else if self.target_scope == WriteScope::Project
            && (source == Some(WriteScope::Global) || inherited_custom)
        {
            ConfigOutcome::Write {
                key: key.to_owned(),
                value: "*".to_owned(),
                scope: self.target_scope,
            }
        } else {
            ConfigOutcome::None
        }
    }

    pub fn open_inline_choice(&mut self, key: String, options: Vec<String>) {
        let current = self.key_value(&key);
        let position = options
            .iter()
            .position(|option| option == &current)
            .unwrap_or(0);
        self.inline_choice = Some(super::model::InlineChoice {
            target: super::model::InlineChoiceTarget::Key(key),
            options,
            position,
            current,
        });
    }

    pub fn open_inline_model_protocol_choice(&mut self, model_ref: String, current: WireProtocol) {
        let options = wire_protocol_options();
        let position = options
            .iter()
            .position(|option| option == current.as_str())
            .unwrap_or(0);
        self.inline_choice = Some(super::model::InlineChoice {
            target: super::model::InlineChoiceTarget::ModelProtocol(model_ref),
            options,
            position,
            current: current.as_str().to_owned(),
        });
    }

    pub fn close_inline_choice(&mut self) {
        self.inline_choice = None;
    }

    pub fn move_inline_choice(&mut self, forward: bool) {
        if let Some(choice) = &mut self.inline_choice {
            let last = choice.options.len().saturating_sub(1);
            choice.position = if forward {
                (choice.position + 1).min(last)
            } else {
                choice.position.saturating_sub(1)
            };
        }
    }

    pub fn confirm_inline_choice(&mut self) -> ConfigOutcome {
        let Some(choice) = self.inline_choice.take() else {
            return ConfigOutcome::None;
        };
        let Some(value) = choice.selected_value().map(str::to_owned) else {
            return ConfigOutcome::None;
        };
        match choice.target {
            super::model::InlineChoiceTarget::Key(key) => ConfigOutcome::Write {
                key,
                value,
                scope: self.target_scope,
            },
            super::model::InlineChoiceTarget::ModelProtocol(model_ref) => {
                if value == WireProtocol::Auto.as_str() {
                    ConfigOutcome::ClearModelProtocol {
                        model_ref,
                        scope: self.target_scope,
                    }
                } else {
                    let Some(protocol) = WireProtocol::parse(&value) else {
                        return ConfigOutcome::None;
                    };
                    ConfigOutcome::SetModelProtocol {
                        model_ref,
                        protocol,
                        scope: self.target_scope,
                    }
                }
            }
        }
    }

    pub fn step_choice_value(&mut self, forward: bool) -> Option<ConfigOutcome> {
        let item = self.selected_item()?.clone();
        match item.action {
            ConfigItemAction::PickChoice { key, options } => {
                if options.is_empty() {
                    return None;
                }
                let current = self.key_value(&key);
                let position = options.iter().position(|option| option == &current);
                let next = match (position, forward) {
                    (Some(pos), true) => (pos + 1).min(options.len() - 1),
                    (Some(pos), false) => pos.saturating_sub(1),
                    (None, true) => 0,
                    (None, false) => return None,
                };
                if position == Some(next) {
                    return None;
                }
                Some(ConfigOutcome::Write {
                    key,
                    value: options[next].clone(),
                    scope: self.target_scope,
                })
            }
            ConfigItemAction::PickModelProtocol { model_ref, current } => {
                let options = wire_protocol_options();
                let position = options.iter().position(|option| option == current.as_str());
                let next = match (position, forward) {
                    (Some(pos), true) => (pos + 1).min(options.len() - 1),
                    (Some(pos), false) => pos.saturating_sub(1),
                    (None, true) => 0,
                    (None, false) => return None,
                };
                if position == Some(next) {
                    return None;
                }
                let value = options[next].clone();
                if value == WireProtocol::Auto.as_str() {
                    Some(ConfigOutcome::ClearModelProtocol {
                        model_ref,
                        scope: self.target_scope,
                    })
                } else {
                    Some(ConfigOutcome::SetModelProtocol {
                        model_ref,
                        protocol: WireProtocol::parse(&value)?,
                        scope: self.target_scope,
                    })
                }
            }
            _ => None,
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
            Some(ConfigEdit::Value { editor, .. })
            | Some(ConfigEdit::NewModelProtocol { editor }) => {
                editor.insert(&cleaned);
            }
            Some(ConfigEdit::ModelProtocolChoice {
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
            Some(ConfigEdit::ExtensionDrawer(drawer)) => {
                if let Some(editor) = &mut drawer.editor {
                    editor.insert(&cleaned);
                }
            }
            _ => {}
        }
    }

    pub fn edit_backspace(&mut self) {
        self.editor_scroll = None;
        match &mut self.edit {
            Some(ConfigEdit::Value { editor, .. })
            | Some(ConfigEdit::NewModelProtocol { editor }) => {
                editor.backspace();
            }
            Some(ConfigEdit::ModelProtocolChoice {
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
            Some(ConfigEdit::ExtensionDrawer(drawer)) => {
                if let Some(editor) = &mut drawer.editor {
                    editor.backspace();
                }
            }
            _ => {}
        }
    }

    pub fn active_editor(&self) -> Option<&Editor> {
        match &self.edit {
            Some(ConfigEdit::Value { editor, .. })
            | Some(ConfigEdit::NewModelProtocol { editor }) => Some(editor),
            Some(ConfigEdit::ModelProtocolChoice { filter_editor, .. }) => Some(filter_editor),
            Some(ConfigEdit::ModelEffort(picker)) => {
                if picker.in_effort_stage() {
                    Some(&picker.effort_editor)
                } else {
                    Some(&picker.search_editor)
                }
            }
            Some(ConfigEdit::ExtensionDrawer(drawer)) => drawer.editor.as_ref(),
            Some(ConfigEdit::ConfirmRevoke(_)) => None,
            None => None,
        }
    }

    pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        match &mut self.edit {
            Some(ConfigEdit::Value { editor, .. })
            | Some(ConfigEdit::NewModelProtocol { editor }) => Some(editor),
            Some(ConfigEdit::ModelProtocolChoice { filter_editor, .. }) => Some(filter_editor),
            Some(ConfigEdit::ModelEffort(picker)) => {
                if picker.in_effort_stage() {
                    Some(&mut picker.effort_editor)
                } else {
                    Some(&mut picker.search_editor)
                }
            }
            Some(ConfigEdit::ExtensionDrawer(drawer)) => drawer.editor.as_mut(),
            Some(ConfigEdit::ConfirmRevoke(_)) => None,
            None => None,
        }
    }

    pub fn confirm_edit(&mut self) -> ConfigOutcome {
        if matches!(self.edit, Some(ConfigEdit::ModelEffort(_))) {
            self.model_list_scroll = None;
        }
        match self.edit.take() {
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
            Some(ConfigEdit::Value { key, label, editor }) => {
                if is_numeric_key(&key) {
                    let trimmed = editor.text().trim().to_owned();
                    if !trimmed.is_empty() && trimmed.parse::<u64>().is_err() {
                        self.message = Some(crate::ui::tr_replace(
                            super::strings::MESSAGE_EXPECTED_NUMBER,
                            &[("{key}", &key)],
                        ));
                        self.message_is_error = true;
                        self.edit = Some(ConfigEdit::Value { key, label, editor });
                        return ConfigOutcome::None;
                    }
                    return ConfigOutcome::Write {
                        key,
                        value: trimmed,
                        scope: self.target_scope,
                    };
                }
                ConfigOutcome::Write {
                    key,
                    value: editor.text(),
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
            Some(ConfigEdit::ExtensionDrawer(mut drawer)) => {
                drawer.activate_field();
                self.edit = Some(ConfigEdit::ExtensionDrawer(drawer));
                ConfigOutcome::None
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
        if let Some(ConfigEdit::ExtensionDrawer(mut drawer)) = self.edit.take() {
            if drawer.cancel_field_edit() {
                self.edit = Some(ConfigEdit::ExtensionDrawer(drawer));
                return ConfigOutcome::None;
            }
            self.editor_scroll = None;
            return match drawer.finish_on_exit() {
                Some(apply) => ConfigOutcome::ApplyExtensionConfig(apply),
                None => ConfigOutcome::None,
            };
        }
        if self.edit.take().is_some() {
            return ConfigOutcome::None;
        }
        match &self.route {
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

fn is_numeric_key(key: &str) -> bool {
    matches!(key, "debug_log.max_bytes" | "debug_log.max_files")
}
