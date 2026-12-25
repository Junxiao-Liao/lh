mod actions;
mod inline;
mod input;

use crate::{
    config::{
        model::{ConfigItemAction, ConfigOutcome, ConfigPane},
        surface::ConfigSurface,
    },
    models::ModelSlot,
};

impl ConfigSurface {
    pub fn activate_selected(&mut self) -> ConfigOutcome {
        self.message = None;
        if self.pane == ConfigPane::Rail {
            self.focus_body();
            return ConfigOutcome::None;
        }
        match self.selected_item() {
            Some(item) => self.execute_action(item.action.clone()),
            None => ConfigOutcome::None,
        }
    }

    pub fn toggle_selected(&mut self) -> ConfigOutcome {
        if self.pane == ConfigPane::Rail {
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
        if self.pane == ConfigPane::Rail {
            return ConfigOutcome::None;
        }
        let Some(item) = self.selected_item().cloned() else {
            return ConfigOutcome::None;
        };
        let scope = self.target_scope;
        match item.action {
            ConfigItemAction::PickModelSlot(ModelSlot::Primary) => ConfigOutcome::None,
            ConfigItemAction::PickModelSlot(slot) => ConfigOutcome::ResetSlot { slot, scope },
            ConfigItemAction::PickModelProtocol { model_ref, .. } => {
                ConfigOutcome::ClearModelProtocol { model_ref, scope }
            }
            _ => item
                .reset_key
                .map_or(ConfigOutcome::None, |key| ConfigOutcome::Reset {
                    key,
                    scope,
                }),
        }
    }
}
