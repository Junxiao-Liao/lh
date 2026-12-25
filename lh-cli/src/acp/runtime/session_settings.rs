use lh_core::api::session::NativeDelegation;
use serde_json::{Map, Value};

pub(crate) const NATIVE_DELEGATION_META: &str = "acpc/nativeDelegation";

#[derive(Clone, Default)]
pub(crate) struct SessionSettings {
    pub system_sections: Vec<String>,
    pub native_delegation: NativeDelegation,
}

#[derive(Default)]
pub(crate) struct SettingChanges {
    system_sections: Option<Vec<String>>,
    native_delegation: Option<NativeDelegation>,
}

impl SettingChanges {
    pub(crate) fn requested(
        system_sections: Option<Vec<String>>,
        meta: Option<&Map<String, Value>>,
    ) -> Self {
        let native_delegation = meta
            .and_then(|meta| meta.get(NATIVE_DELEGATION_META))
            .and_then(Value::as_bool)
            .map(|enabled| {
                if enabled {
                    NativeDelegation::Enabled
                } else {
                    NativeDelegation::Disabled
                }
            });
        Self {
            system_sections,
            native_delegation,
        }
    }

    pub(super) fn applied_to(self, current: SessionSettings) -> SessionSettings {
        SessionSettings {
            system_sections: self.system_sections.unwrap_or(current.system_sections),
            native_delegation: self.native_delegation.unwrap_or(current.native_delegation),
        }
    }
}

impl From<SessionSettings> for SettingChanges {
    fn from(settings: SessionSettings) -> Self {
        Self {
            system_sections: Some(settings.system_sections),
            native_delegation: Some(settings.native_delegation),
        }
    }
}
