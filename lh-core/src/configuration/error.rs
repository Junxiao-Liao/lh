use std::{error::Error, fmt};

use rust_i18n::t;

use super::{
    key::ConfigurationKey,
    strings::{
        INVALID_BOOLEAN, INVALID_COUNT, INVALID_MODE, INVALID_MODEL, INVALID_STORED_VALUE,
        SCOPE_REQUIRED, UNKNOWN_KEY, UNKNOWN_STORED_KEY,
    },
    types::WriteScope,
    value::ValueKind,
};
use crate::store::DatabaseError;

#[derive(Debug)]
pub enum ConfigurationError {
    UnknownKey {
        key: String,
    },
    InvalidValue {
        key: ConfigurationKey,
        value: String,
    },
    UnknownStoredKey {
        scope: WriteScope,
        key: String,
    },
    InvalidStoredValue {
        scope: WriteScope,
        key: ConfigurationKey,
    },
    ScopeRequired,
    Database(DatabaseError),
}

impl fmt::Display for ConfigurationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownKey { key } => write!(f, "{}", t!(UNKNOWN_KEY, key = key.as_str())),
            Self::InvalidValue { key, value } => match key.value_kind() {
                ValueKind::Mode => write!(f, "{}", t!(INVALID_MODE, value = value.as_str())),
                ValueKind::Model => write!(f, "{}", t!(INVALID_MODEL, value = value.as_str())),
                ValueKind::Boolean => write!(f, "{}", t!(INVALID_BOOLEAN, value = value.as_str())),
                ValueKind::Count => write!(f, "{}", t!(INVALID_COUNT, value = value.as_str())),
            },
            Self::UnknownStoredKey { scope, key } => write!(
                f,
                "{}",
                t!(
                    UNKNOWN_STORED_KEY,
                    scope = scope.as_str(),
                    key = key.as_str()
                )
            ),
            Self::InvalidStoredValue { scope, key } => write!(
                f,
                "{}",
                t!(
                    INVALID_STORED_VALUE,
                    scope = scope.as_str(),
                    key = key.as_str()
                )
            ),
            Self::ScopeRequired => write!(f, "{}", t!(SCOPE_REQUIRED)),
            Self::Database(source) => write!(f, "{source}"),
        }
    }
}

impl Error for ConfigurationError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
            _ => None,
        }
    }
}

impl From<DatabaseError> for ConfigurationError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}
