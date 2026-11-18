use std::{error::Error, fmt};

use rust_i18n::t;

use super::strings::INVALID_OUTPUT_PATH;
use crate::store::DatabaseError;

#[derive(Debug)]
pub enum OutputFileError {
    Database(DatabaseError),
    InvalidOutputPath(String),
    Io(std::io::Error),
}

impl From<DatabaseError> for OutputFileError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl fmt::Display for OutputFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(source) => write!(f, "{source}"),
            Self::InvalidOutputPath(path) => {
                write!(f, "{}", t!(INVALID_OUTPUT_PATH, path = format!("{path:?}")))
            }
            Self::Io(source) => write!(
                f,
                "{}",
                t!(super::strings::SPOOL_FAILED, detail = source.to_string())
            ),
        }
    }
}

impl Error for OutputFileError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
            Self::InvalidOutputPath(_) => None,
            Self::Io(source) => Some(source),
        }
    }
}
