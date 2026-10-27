use std::path::{Component, Path};

use crate::session_store::{StoreError, TimestampMs};

use super::{byte_count::ByteCount, id::OutputFileId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputFile {
    pub id: OutputFileId,
    pub path: String,
    pub byte_count: ByteCount,
    pub created_at: TimestampMs,
}

pub(crate) fn validate_path(path: &str) -> Result<(), StoreError> {
    if path.contains(['\\', '\0'])
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || !Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err(StoreError::InvalidOutputPath(path.into()));
    }
    Ok(())
}
