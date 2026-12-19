use std::fmt;

use rust_i18n::t;

use super::strings::{BOOT_FAILED, INTERRUPTED, RUNTIME_UNAVAILABLE};

#[derive(Debug)]
pub enum SandboxError {
    RuntimeUnavailable { detail: String },
    BootFailed { detail: String },
    Interrupted,
}

impl fmt::Display for SandboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RuntimeUnavailable { detail } => {
                write!(f, "{}", t!(RUNTIME_UNAVAILABLE, detail = detail))
            }
            Self::BootFailed { detail } => write!(f, "{}", t!(BOOT_FAILED, detail = detail)),
            Self::Interrupted => write!(f, "{}", t!(INTERRUPTED)),
        }
    }
}

impl std::error::Error for SandboxError {}
