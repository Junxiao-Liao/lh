use std::fmt;

use rust_i18n::t;

use super::strings::{INVALID_DISPOSITION, INVALID_STATE};
use crate::store::DatabaseError;

#[derive(Debug)]
pub enum AgentsError {
    Database(DatabaseError),
    InvalidState { value: String },
    InvalidDisposition { value: String },
}

impl From<DatabaseError> for AgentsError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl fmt::Display for AgentsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Database(source) => source.to_string(),
            Self::InvalidState { value } => t!(INVALID_STATE, value = value.as_str()).to_string(),
            Self::InvalidDisposition { value } => {
                t!(INVALID_DISPOSITION, value = value.as_str()).to_string()
            }
        };
        formatter.write_str(&text)
    }
}

impl std::error::Error for AgentsError {}
