use std::{error::Error, fmt};

use rust_i18n::t;

use super::strings::EMPTY_CONTENT;
use crate::store::DatabaseError;

#[derive(Debug)]
pub enum SessionPlanError {
    Database(DatabaseError),
    EmptyContent { position: usize },
}

impl From<DatabaseError> for SessionPlanError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl fmt::Display for SessionPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(source) => write!(f, "{source}"),
            Self::EmptyContent { position } => {
                write!(f, "{}", t!(EMPTY_CONTENT, position = position))
            }
        }
    }
}

impl Error for SessionPlanError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
            Self::EmptyContent { .. } => None,
        }
    }
}
