use std::{
    fs::{self, File},
    io::{self, Write},
    path::Path,
};

use crate::store::TimestampMs;

use super::{
    error::OutputFileError,
    output_files::{ByteCount, OutputFile, OutputFileId, OutputRecorder},
    tool_result::OutputFileReference,
};

pub struct OutputSpool {
    file: File,
    bytes_written: u64,
}

impl OutputSpool {
    pub fn create(file_path: &Path) -> io::Result<Self> {
        if let Some(parent) = file_path.parent() {
            fs::create_dir_all(parent)?;
        }
        Ok(Self {
            file: File::create(file_path)?,
            bytes_written: 0,
        })
    }

    pub fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.file.write_all(bytes)?;
        self.bytes_written += bytes.len() as u64;
        Ok(())
    }

    /// The exact bytes spooled so far, for updating an already-registered
    /// output-file record when a background task finishes.
    pub fn byte_count(&self) -> u64 {
        self.bytes_written
    }

    pub async fn finish(
        self,
        recorder: &OutputRecorder,
        output_file_id: &OutputFileId,
        recorded_path: &str,
        created_at: TimestampMs,
    ) -> Result<OutputFileReference, OutputFileError> {
        let file = OutputFile {
            id: output_file_id.clone(),
            path: recorded_path.to_owned(),
            byte_count: ByteCount(i64::try_from(self.bytes_written).unwrap_or(i64::MAX)),
            created_at,
        };
        recorder.record(&file).await?;
        Ok(OutputFileReference {
            output_file_id: file.id,
            path: file.path,
        })
    }
}

/// Writes complete bytes to a spool file and registers the output-file record
/// before returning its reference.
pub async fn save_spool(
    spool_path: &Path,
    bytes: &[u8],
    recorder: &OutputRecorder,
    output_file_id: &OutputFileId,
    recorded_path: &str,
    created_at: TimestampMs,
) -> Result<OutputFileReference, OutputFileError> {
    let mut spool = OutputSpool::create(spool_path).map_err(OutputFileError::Io)?;
    spool.write(bytes).map_err(OutputFileError::Io)?;
    spool
        .finish(recorder, output_file_id, recorded_path, created_at)
        .await
}
