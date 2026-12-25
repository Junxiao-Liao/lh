use lh_core::api::models::WireProtocol;

use super::smallest_allowed_number;
use crate::{
    composer::Editor,
    config::{
        key_catalog::wire_protocol_options,
        model::{ConfigEdit, ConfigOutcome, ConfigPane, ConfigRoute},
        strings,
        surface::ConfigSurface,
    },
    models::{ModelEffortCommit, format_effort},
    selection::Selection,
};

impl ConfigSurface {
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
                if let Some(smallest) = smallest_allowed_number(&key) {
                    let trimmed = editor.text().trim().to_owned();
                    if trimmed.is_empty() {
                        return ConfigOutcome::Reset {
                            key,
                            scope: self.target_scope,
                        };
                    }
                    if !trimmed
                        .parse::<u64>()
                        .is_ok_and(|number| number >= smallest)
                    {
                        self.message = Some(crate::ui::tr_replace(
                            strings::MESSAGE_EXPECTED_NUMBER,
                            &[("{smallest}", &smallest.to_string())],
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
            Some(ConfigEdit::ModelEffort(picker)) => self.confirm_model_effort(*picker),
            Some(ConfigEdit::ExtensionDrawer(mut drawer)) => {
                drawer.activate_field();
                self.edit = Some(ConfigEdit::ExtensionDrawer(drawer));
                ConfigOutcome::None
            }
            Some(ConfigEdit::ConfirmRevoke(entry)) => ConfigOutcome::Revoke(entry),
            None => ConfigOutcome::None,
        }
    }

    fn confirm_model_effort(
        &mut self,
        mut picker: crate::models::ModelEffortPicker,
    ) -> ConfigOutcome {
        if picker.advance_to_effort_for_commit() {
            self.edit = Some(ConfigEdit::ModelEffort(Box::new(picker)));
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
                self.edit = Some(ConfigEdit::ModelEffort(Box::new(picker)));
                ConfigOutcome::None
            }
        }
    }

    pub fn cancel(&mut self) -> ConfigOutcome {
        self.cancel_with_split(false)
    }

    pub fn cancel_with_split(&mut self, is_split: bool) -> ConfigOutcome {
        if matches!(self.edit, Some(ConfigEdit::ModelEffort(_))) {
            self.model_list_scroll = None;
        }
        match self.edit.take() {
            Some(ConfigEdit::ExtensionDrawer(mut drawer)) => {
                if drawer.close_inner_layer() {
                    self.edit = Some(ConfigEdit::ExtensionDrawer(drawer));
                    return ConfigOutcome::None;
                }
                self.editor_scroll = None;
                return drawer
                    .finish_on_exit()
                    .map_or(ConfigOutcome::None, ConfigOutcome::ApplyExtensionConfig);
            }
            Some(_) => return ConfigOutcome::None,
            None => {}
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
