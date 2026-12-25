use lh_core::api::extensions::InstallError;

use crate::update::UpdateError;

const FAILED_EXIT_CODE: i32 = 1;
const INTERRUPTED_EXIT_CODE: i32 = 130;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandFailure {
    Failed(String),
    Interrupted(String),
}

impl CommandFailure {
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Failed(_) => FAILED_EXIT_CODE,
            Self::Interrupted(_) => INTERRUPTED_EXIT_CODE,
        }
    }

    pub fn is_interrupted(&self) -> bool {
        matches!(self, Self::Interrupted(_))
    }
}

impl std::fmt::Display for CommandFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed(message) | Self::Interrupted(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for CommandFailure {}

impl From<String> for CommandFailure {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

impl From<InstallError> for CommandFailure {
    fn from(error: InstallError) -> Self {
        match error {
            InstallError::Interrupted => Self::Interrupted(error.to_string()),
            _ => Self::Failed(error.to_string()),
        }
    }
}

impl From<UpdateError> for CommandFailure {
    fn from(error: UpdateError) -> Self {
        match error {
            UpdateError::UpdateInterrupted | UpdateError::UninstallInterrupted { .. } => {
                Self::Interrupted(error.to_string())
            }
            _ => Self::Failed(error.to_string()),
        }
    }
}
