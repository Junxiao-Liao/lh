use std::{fs, io, path::Path};

use rust_i18n::t;

use super::strings::{FILE_READ_FAILED, FILE_TOO_LARGE};

pub(crate) const MAX_FILE_BYTES: u64 = 1024 * 1024 * 1024;
pub(crate) const MAX_IMAGE_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Debug)]
pub(crate) enum ReadFailure {
    TooLarge { bytes: u64, limit: u64 },
    Io(io::Error),
}

impl ReadFailure {
    pub(crate) fn message(&self) -> String {
        match self {
            Self::TooLarge { bytes, limit } => {
                t!(FILE_TOO_LARGE, bytes = bytes, limit = limit).to_string()
            }
            Self::Io(source) => t!(FILE_READ_FAILED, detail = source.to_string()).to_string(),
        }
    }

    pub(super) fn check_size(bytes: u64, limit: u64) -> Result<(), Self> {
        if bytes > limit {
            Err(Self::TooLarge { bytes, limit })
        } else {
            Ok(())
        }
    }
}

pub(super) fn read_bytes(path: &Path, limit: u64) -> Result<Vec<u8>, ReadFailure> {
    let metadata = fs::metadata(path).map_err(ReadFailure::Io)?;
    ReadFailure::check_size(metadata.len(), limit)?;
    fs::read(path).map_err(ReadFailure::Io)
}
