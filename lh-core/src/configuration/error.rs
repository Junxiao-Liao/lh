use std::{error::Error, fmt};

use rust_i18n::t;

use super::strings::UNKNOWN_KEY;
use crate::store::DatabaseError;

#[derive(Debug)]
pub enum ConfigurationError {
    UnknownKey { key: String },
    InvalidValue { key: String, message: String },
    Database(DatabaseError),
}

impl fmt::Display for ConfigurationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownKey { key } => write!(f, "{}", t!(UNKNOWN_KEY, key = key.as_str())),
            Self::InvalidValue { message, .. } => write!(f, "{message}"),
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
