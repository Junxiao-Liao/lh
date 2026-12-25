use rust_i18n::t;

use super::state::{AppState, Overlay};
use crate::{config::ConfigEdit, models::ModelEffortPicker, onboarding::SetupValues};

impl AppState {
    pub fn active_model(&self) -> Option<String> {
        self.active_session()
            .map(|session| session.model.clone())
            .filter(|model| !model.is_empty() && model != t!("app.no_model").as_ref())
    }

    pub fn provider_ids(&self) -> Vec<String> {
        self.providers
            .iter()
            .map(|provider| provider.id.clone())
            .collect()
    }

    pub fn setup_values(&self) -> SetupValues<'_> {
        SetupValues {
            connected_providers: self
                .providers
                .iter()
                .filter(|provider| provider.is_connected())
                .map(|provider| provider.id.as_str())
                .collect(),
            model: self.active_model(),
            permission_mode: &self.mode,
            edit_mode: &self.edit_mode,
        }
    }

    pub fn loading_model_picker_mut(&mut self) -> Option<&mut ModelEffortPicker> {
        self.overlay_stack
            .iter_mut()
            .rev()
            .filter_map(|overlay| match overlay {
                Overlay::ModelEffort(picker) => Some(picker.as_mut()),
                Overlay::Config(surface) => match &mut surface.edit {
                    Some(ConfigEdit::ModelEffort(picker)) => Some(picker),
                    _ => None,
                },
                _ => None,
            })
            .find(|picker| picker.loading)
    }
}
