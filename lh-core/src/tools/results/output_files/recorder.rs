use crate::store::SessionDatabase;

use super::{OutputFile, OutputFiles};
use crate::tools::results::error::OutputFileError;

pub struct OutputRecorder {
    output_files: OutputFiles,
}

impl OutputRecorder {
    pub fn new(database: &SessionDatabase) -> Self {
        Self {
            output_files: OutputFiles::new(database),
        }
    }

    pub async fn record(&mut self, output: &OutputFile) -> Result<(), OutputFileError> {
        self.output_files.record(output).await
    }
}
