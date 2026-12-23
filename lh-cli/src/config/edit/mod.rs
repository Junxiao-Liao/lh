mod actions;
mod inline;
mod input;

use crate::{
    config::{
        model::{ConfigEdit, ConfigItemAction, ConfigOutcome, ConfigPane},
        surface::ConfigSurface,
    },
    models::ModelSlot,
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
}

pub(super) fn is_numeric_key(key: &str) -> bool {
    matches!(key, "debug_log.max_bytes" | "debug_log.max_files")
}
