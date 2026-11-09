use std::{error::Error, fmt};

use rust_i18n::t;

use super::{
    strings::{INVALID_STORED_VALUE, SCOPE_REQUIRED, UNKNOWN_KEY, UNKNOWN_STORED_KEY},
    types::WriteScope,
};
use crate::store::DatabaseError;

#[derive(Debug)]
pub enum ConfigurationError {
    UnknownKey { key: String },
    InvalidValue { key: String, message: String },
    UnknownStoredKey { scope: WriteScope, key: String },
    InvalidStoredValue { scope: WriteScope, key: String },
    ScopeRequired,
    Database(DatabaseError),
}

impl fmt::Display for ConfigurationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownKey { key } => write!(f, "{}", t!(UNKNOWN_KEY, key = key.as_str())),
            Self::InvalidValue { message, .. } => write!(f, "{message}"),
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
