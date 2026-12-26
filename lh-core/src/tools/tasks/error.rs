use std::{error::Error, fmt};

use rust_i18n::t;

use super::strings::{INVALID_DISPOSITION, INVALID_STATE, OUTPUT_UNREADABLE, UNKNOWN_TASK};
use crate::{
    input_admission::InputAdmissionError, session_events::TaskId, store::DatabaseError,
    tools::results::OutputFileError,
};

#[derive(Debug)]
pub enum BackgroundTaskError {
    Database(DatabaseError),
    Admission(InputAdmissionError),
    OutputFile(OutputFileError),
    UnknownTask { task_id: TaskId },
    InvalidState { value: String },
    InvalidDisposition { value: String },
    PayloadEncode { source: serde_json::Error },
    OutputUnreadable { source: std::io::Error },
}

impl From<DatabaseError> for BackgroundTaskError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl From<InputAdmissionError> for BackgroundTaskError {
    fn from(source: InputAdmissionError) -> Self {
        Self::Admission(source)
    }
}

impl From<OutputFileError> for BackgroundTaskError {
    fn from(source: OutputFileError) -> Self {
        Self::OutputFile(source)
    }
}

impl fmt::Display for BackgroundTaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(source) => write!(f, "{source}"),
            Self::Admission(source) => write!(f, "{source}"),
            Self::OutputFile(source) => write!(f, "{source}"),
            Self::UnknownTask { task_id } => {
                write!(f, "{}", t!(UNKNOWN_TASK, task_id = task_id.as_str()))
            }
            Self::InvalidState { value } => {
                write!(f, "{}", t!(INVALID_STATE, value = value.as_str()))
            }
            Self::InvalidDisposition { value } => {
                write!(f, "{}", t!(INVALID_DISPOSITION, value = value.as_str()))
            }
            Self::PayloadEncode { source } => write!(
                f,
                "{}",
                t!(
                    crate::tools::strings::TASK_NOTIFICATION_PAYLOAD,
                    source = source.to_string()
                )
            ),
            Self::OutputUnreadable { source } => {
                write!(f, "{}", t!(OUTPUT_UNREADABLE, reason = source.to_string()))
            }
        }
    }
}

impl Error for BackgroundTaskError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
            Self::Admission(source) => Some(source),
            Self::OutputFile(source) => Some(source),
            Self::PayloadEncode { source } => Some(source),
            Self::OutputUnreadable { source } => Some(source),
            _ => None,
        }
    }
}
