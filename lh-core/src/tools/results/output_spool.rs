use std::{io, path::Path};

use crate::store::{BoundedSpool, SpoolCap, TimestampMs};

use super::{
    error::OutputFileError,
    output_files::{ByteCount, OutputFile, OutputFileId, OutputRecorder},
    tool_result::OutputFileReference,
};

pub struct OutputSpool {
    inner: BoundedSpool,
}

impl OutputSpool {
    pub fn create(file_path: &Path) -> io::Result<Self> {
        Self::create_with_cap(file_path, SpoolCap::bash())
    }

    pub fn create_with_cap(file_path: &Path, cap: SpoolCap) -> io::Result<Self> {
        Ok(Self {
            inner: BoundedSpool::create(file_path, cap)?,
        })
    }

    pub fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.inner.write(bytes)
    }

    pub fn finalize(&mut self) -> io::Result<()> {
        self.inner.finalize()
    }

    pub fn byte_count(&self) -> u64 {
        self.inner.byte_count()
    }

    pub fn total_observed(&self) -> u64 {
        self.inner.total_observed()
    }

    pub fn is_truncated(&self) -> bool {
        self.inner.is_truncated()
    }

    pub async fn finish(
        mut self,
        recorder: &OutputRecorder,
        output_file_id: &OutputFileId,
        recorded_path: &str,
        created_at: TimestampMs,
    ) -> Result<OutputFileReference, OutputFileError> {
        self.inner.finalize().map_err(OutputFileError::Io)?;
        let file = OutputFile {
            id: output_file_id.clone(),
            path: recorded_path.to_owned(),
            byte_count: ByteCount(i64::try_from(self.inner.byte_count()).unwrap_or(i64::MAX)),
            created_at,
        };
        recorder.record(&file).await?;
        Ok(OutputFileReference {
            output_file_id: file.id,
            path: file.path,
        })
    }
}

pub(crate) struct SaveSpoolSpec<'a> {
    pub spool_path: &'a Path,
    pub bytes: &'a [u8],
    pub cap: SpoolCap,
    pub recorder: &'a OutputRecorder,
    pub output_file_id: &'a OutputFileId,
    pub recorded_path: &'a str,
    pub created_at: TimestampMs,
}

pub(crate) async fn save_spool(
    spool_path: &Path,
    bytes: &[u8],
    recorder: &OutputRecorder,
    output_file_id: &OutputFileId,
    recorded_path: &str,
    created_at: TimestampMs,
) -> Result<OutputFileReference, OutputFileError> {
    save_spool_with_cap(SaveSpoolSpec {
        spool_path,
        bytes,
        cap: SpoolCap::tool_report(),
        recorder,
        output_file_id,
        recorded_path,
        created_at,
    })
    .await
}

pub(crate) async fn save_spool_with_cap(
    spec: SaveSpoolSpec<'_>,
) -> Result<OutputFileReference, OutputFileError> {
    let mut spool =
        OutputSpool::create_with_cap(spec.spool_path, spec.cap).map_err(OutputFileError::Io)?;
    spool.write(spec.bytes).map_err(OutputFileError::Io)?;
    spool
        .finish(
            spec.recorder,
            spec.output_file_id,
            spec.recorded_path,
            spec.created_at,
        )
        .await
}
