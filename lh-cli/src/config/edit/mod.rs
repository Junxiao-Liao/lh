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

pub(super) fn smallest_allowed_number(key: &str) -> Option<u64> {
    match key {
        "debug_log.max_files" => Some(0),
        "debug_log.max_bytes"
        | "storage.max_sessions_per_project"
        | "storage.max_session_age_days"
        | "storage.max_deep_research_runs_per_project"
        | "storage.max_project_bytes" => Some(1),
        _ => None,
    }
}
