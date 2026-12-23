use lh_core::api::config::WriteScope;

use super::cascade::ModelSlot;
use crate::config::{ConfigPageId, ConfigRoute};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerContinuation {
    Close,
    ReturnToConfig {
        route: ConfigRoute,
        scope: WriteScope,
        onboarding_entry_page: Option<ConfigPageId>,
    },
    ReturnToOnboarding,
    EnterAutoMode,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelPickerTarget {
    SessionModel {
        continuation: PickerContinuation,
    },
    ConfigKey {
        key: String,
        label: String,
        continuation: PickerContinuation,
    },
    Slot {
        slot: ModelSlot,
        continuation: PickerContinuation,
    },
    AutoModeReviewer,
}

impl ModelPickerTarget {
    pub fn continuation(&self) -> PickerContinuation {
        match self {
            Self::SessionModel { continuation }
            | Self::ConfigKey { continuation, .. }
            | Self::Slot { continuation, .. } => continuation.clone(),
            Self::AutoModeReviewer => PickerContinuation::Close,
        }
    }

    pub fn slot(&self) -> ModelSlot {
        match self {
            Self::SessionModel { .. } => ModelSlot::Primary,
            Self::ConfigKey { key, .. } => {
                ModelSlot::from_model_key(key).unwrap_or(ModelSlot::Primary)
            }
            Self::Slot { slot, .. } => *slot,
            Self::AutoModeReviewer => ModelSlot::Reviewer,
        }
    }
}
