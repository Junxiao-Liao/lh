use std::fmt;

use rust_i18n::t;

use super::strings::{BOOT_FAILED, RUNTIME_UNAVAILABLE};

/// What starting or reaching the sandbox guest can fail with. A running
/// command's own failure or a VM death is reported through the tool result,
/// not this error.
#[derive(Debug)]
pub enum SandboxError {
    RuntimeUnavailable { detail: String },
    BootFailed { detail: String },
}

impl fmt::Display for SandboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RuntimeUnavailable { detail } => {
                write!(f, "{}", t!(RUNTIME_UNAVAILABLE, detail = detail))
            }
            Self::BootFailed { detail } => write!(f, "{}", t!(BOOT_FAILED, detail = detail)),
        }
    }
}

impl std::error::Error for SandboxError {}