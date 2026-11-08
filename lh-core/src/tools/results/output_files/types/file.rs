use std::path::{Component, Path};

use crate::store::TimestampMs;

use super::super::super::error::OutputFileError;

use super::{byte_count::ByteCount, id::OutputFileId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputFile {
    pub id: OutputFileId,
    pub path: String,
    pub byte_count: ByteCount,
    pub created_at: TimestampMs,
}

pub(crate) fn validate_path(path: &str) -> Result<(), OutputFileError> {
    if path.contains(['\\', '\0'])
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || !Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err(OutputFileError::InvalidOutputPath(path.into()));
    }
    Ok(())
}
