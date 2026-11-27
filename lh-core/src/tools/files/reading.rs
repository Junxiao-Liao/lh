use std::io;
#[cfg(not(feature = "sandbox"))]
use std::{fs, path::Path};

use rust_i18n::t;

use super::strings::{FILE_READ_FAILED, FILE_TOO_LARGE};

pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug)]
pub enum ReadFailure {
    TooLarge { bytes: u64 },
    Io(io::Error),
}

impl ReadFailure {
    pub fn message(&self) -> String {
        match self {
            Self::TooLarge { bytes } => {
                t!(FILE_TOO_LARGE, bytes = bytes, limit = MAX_FILE_BYTES).to_string()
            }
            Self::Io(source) => t!(FILE_READ_FAILED, detail = source.to_string()).to_string(),
        }
    }
}

#[cfg(not(feature = "sandbox"))]
pub fn read_bytes(path: &Path) -> Result<Vec<u8>, ReadFailure> {
    let metadata = fs::metadata(path).map_err(ReadFailure::Io)?;
    if metadata.len() > MAX_FILE_BYTES {
        return Err(ReadFailure::TooLarge {
            bytes: metadata.len(),
        });
    }
    fs::read(path).map_err(ReadFailure::Io)
}
