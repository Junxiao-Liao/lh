use rust_i18n::t;

use super::show_setup_error;
use crate::app::{
    effect::Effect,
    state::{AppState, EngineMessage, ToastKind},
};

pub(super) fn handle(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
    match message {
        EngineMessage::ModelsLoaded(catalog) => {
            if let Some(picker) = state.loading_model_picker_mut() {
                picker.set_catalog(catalog);
            }
            Vec::new()
        }
        EngineMessage::ModelSet {
            reference,
            scope,
            result,
        } => {
            match result {
                Ok(()) => {
                    let message = t!(
                        "app.model_set_saved",
                        reference = reference,
                        scope = scope.as_str()
                    )
                    .to_string();
                    state.set_toast(message, ToastKind::Success);
                }
                Err(error) => {
                    state.set_toast(error.clone(), ToastKind::Error);
                    show_setup_error(state, error);
                }
            }
            Vec::new()
        }
        _ => Vec::new(),
    }
}
