use std::{fmt, path::PathBuf};

use rust_i18n::t;

use super::strings::{
    BOOT_FAILED, INTERRUPTED, RUNTIME_UNAVAILABLE, STATE_NOT_HIDDEN, WORKSPACE_INSIDE_STATE,
};

#[derive(Debug)]
pub enum SandboxError {
    RuntimeUnavailable { detail: String },
    BootFailed { detail: String },
    WorkspaceInsideState { workspace: PathBuf },
    StateNotHidden { directory: PathBuf, detail: String },
    Interrupted,
}

impl fmt::Display for SandboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RuntimeUnavailable { detail } => {
                write!(f, "{}", t!(RUNTIME_UNAVAILABLE, detail = detail))
            }
            Self::BootFailed { detail } => write!(f, "{}", t!(BOOT_FAILED, detail = detail)),
            Self::WorkspaceInsideState { workspace } => write!(
                f,
                "{}",
                t!(WORKSPACE_INSIDE_STATE, workspace = workspace.display())
            ),
            Self::StateNotHidden { directory, detail } => write!(
                f,
                "{}",
                t!(
                    STATE_NOT_HIDDEN,
                    directory = directory.display(),
                    detail = detail
                )
            ),
            Self::Interrupted => write!(f, "{}", t!(INTERRUPTED)),
        }
    }
}

impl std::error::Error for SandboxError {}
