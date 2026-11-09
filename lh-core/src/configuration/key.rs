use std::num::NonZeroU32;

use super::{
    error::ConfigurationError,
    value::{ConfigurationValue, ValueKind},
};
use crate::tools::approval::ApprovalMode;

pub(crate) const DEFAULT_MAX_CONCURRENT: NonZeroU32 = match NonZeroU32::new(2) {
    Some(value) => value,
    None => panic!("the default subagent concurrency cap must be non-zero"),
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ConfigurationKey {
    ApprovalMode,
    SubagentsDefaultModel,
    SubagentsModelsExplore,
    SubagentsModelsGeneral,
    SubagentsGeneralEnabled,
    SubagentsMaxConcurrent,
}

impl ConfigurationKey {
    pub const ALL: [Self; 6] = [
        Self::ApprovalMode,
        Self::SubagentsDefaultModel,
        Self::SubagentsModelsExplore,
        Self::SubagentsModelsGeneral,
        Self::SubagentsGeneralEnabled,
        Self::SubagentsMaxConcurrent,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ApprovalMode => "approval.mode",
            Self::SubagentsDefaultModel => "subagents.default_model",
            Self::SubagentsModelsExplore => "subagents.models.explore",
            Self::SubagentsModelsGeneral => "subagents.models.general",
            Self::SubagentsGeneralEnabled => "subagents.general.enabled",
            Self::SubagentsMaxConcurrent => "subagents.max_concurrent",
        }
    }

    pub fn parse(name: &str) -> Result<Self, ConfigurationError> {
        Self::ALL
            .into_iter()
            .find(|key| key.as_str() == name)
            .ok_or_else(|| ConfigurationError::UnknownKey {
                key: name.to_owned(),
            })
    }

    pub fn parse_value(self, text: &str) -> Result<ConfigurationValue, ConfigurationError> {
        self.value_kind()
            .parse(text)
            .ok_or_else(|| ConfigurationError::InvalidValue {
                key: self,
                value: text.to_owned(),
            })
    }

    pub(crate) fn value_kind(self) -> ValueKind {
        match self {
            Self::ApprovalMode => ValueKind::Mode,
            Self::SubagentsDefaultModel
            | Self::SubagentsModelsExplore
            | Self::SubagentsModelsGeneral => ValueKind::Model,
            Self::SubagentsGeneralEnabled => ValueKind::Boolean,
            Self::SubagentsMaxConcurrent => ValueKind::Count,
        }
    }

    pub(crate) fn default_value(self) -> Option<ConfigurationValue> {
        match self {
            Self::ApprovalMode => Some(ConfigurationValue::Mode(ApprovalMode::default())),
            Self::SubagentsGeneralEnabled => Some(ConfigurationValue::Boolean(false)),
            Self::SubagentsMaxConcurrent => Some(ConfigurationValue::Count(DEFAULT_MAX_CONCURRENT)),
            Self::SubagentsDefaultModel
            | Self::SubagentsModelsExplore
            | Self::SubagentsModelsGeneral => None,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn every_key_round_trips_through_its_name() {
        for key in ConfigurationKey::ALL {
            assert_eq!(ConfigurationKey::parse(key.as_str()).unwrap(), key);
        }
        assert!(ConfigurationKey::parse("approval.timeout").is_err());
    }

    #[test]
    fn a_value_is_parsed_with_its_keys_own_kind() {
        assert_eq!(
            ConfigurationKey::ApprovalMode.parse_value("auto").unwrap(),
            ConfigurationValue::Mode(ApprovalMode::Auto)
        );
        assert_eq!(
            ConfigurationKey::SubagentsDefaultModel
                .parse_value("openrouter/m")
                .unwrap(),
            ConfigurationValue::Model(
                crate::provider::ModelReference::parse("openrouter/m").unwrap()
            )
        );
        assert_eq!(
            ConfigurationKey::SubagentsMaxConcurrent
                .parse_value("4")
                .unwrap(),
            ConfigurationValue::Count(NonZeroU32::new(4).unwrap())
        );
        assert!(
            ConfigurationKey::SubagentsMaxConcurrent
                .parse_value("0")
                .is_err()
        );
        assert!(
            ConfigurationKey::SubagentsGeneralEnabled
                .parse_value("yes")
                .is_err()
        );
    }
}
