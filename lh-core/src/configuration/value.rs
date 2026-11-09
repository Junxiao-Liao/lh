use std::num::NonZeroU32;

use crate::{provider::ModelReference, tools::approval::ApprovalMode};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigurationValue {
    Mode(ApprovalMode),
    Model(ModelReference),
    Boolean(bool),
    Count(NonZeroU32),
}

impl ConfigurationValue {
    pub fn to_text(&self) -> String {
        match self {
            Self::Mode(mode) => mode.as_str().to_owned(),
            Self::Model(reference) => reference.as_str().to_owned(),
            Self::Boolean(value) => value.to_string(),
            Self::Count(value) => value.get().to_string(),
        }
    }

    pub(crate) fn as_mode(&self) -> Option<ApprovalMode> {
        match self {
            Self::Mode(mode) => Some(*mode),
            _ => None,
        }
    }

    pub(crate) fn as_model(&self) -> Option<&ModelReference> {
        match self {
            Self::Model(reference) => Some(reference),
            _ => None,
        }
    }

    pub(crate) fn as_boolean(&self) -> Option<bool> {
        match self {
            Self::Boolean(value) => Some(*value),
            _ => None,
        }
    }

    pub(crate) fn as_count(&self) -> Option<NonZeroU32> {
        match self {
            Self::Count(value) => Some(*value),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ValueKind {
    Mode,
    Model,
    Boolean,
    Count,
}

impl ValueKind {
    pub(crate) fn parse(self, text: &str) -> Option<ConfigurationValue> {
        match self {
            Self::Mode => ApprovalMode::parse(text).map(ConfigurationValue::Mode),
            Self::Model => ModelReference::parse(text).map(ConfigurationValue::Model),
            Self::Boolean => parse_boolean(text).map(ConfigurationValue::Boolean),
            Self::Count => parse_count(text).map(ConfigurationValue::Count),
        }
    }
}

fn parse_boolean(text: &str) -> Option<bool> {
    match text {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn parse_count(text: &str) -> Option<NonZeroU32> {
    text.parse::<u32>().ok().and_then(NonZeroU32::new)
}
