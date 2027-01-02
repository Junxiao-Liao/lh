use std::{error::Error, fmt, path::PathBuf};

use rust_i18n::t;

use super::strings;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CpuProfileError {
    Unavailable,
    AlreadyRunning { seconds_left: u64 },
    NotStarted { detail: String },
    NotRead { detail: String },
    NotSaved { path: PathBuf },
}

impl fmt::Display for CpuProfileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Unavailable => t!(strings::UNAVAILABLE),
            Self::AlreadyRunning { seconds_left } => {
                t!(strings::ALREADY_RUNNING, seconds = seconds_left)
            }
            Self::NotStarted { detail } => t!(strings::NOT_STARTED, detail = detail.as_str()),
            Self::NotRead { detail } => t!(strings::NOT_READ, detail = detail.as_str()),
            Self::NotSaved { path } => t!(strings::NOT_SAVED, path = path.display()),
        };
        formatter.write_str(&text)
    }
}

impl Error for CpuProfileError {}
