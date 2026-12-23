use rust_i18n::t;

use super::{
    orm::OutputFileRow,
    types::{ByteCount, OutputFile, OutputFileId, validate_path},
};
use crate::{
    store::{SessionDatabase, failure},
    tools::results::error::OutputFileError,
};

#[derive(Clone)]
pub(crate) struct OutputFiles {
    database: SessionDatabase,
}

impl OutputFiles {
    pub(crate) fn new(database: &SessionDatabase) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub(crate) async fn record(&self, output: &OutputFile) -> Result<(), OutputFileError> {
        validate_path(&output.path)?;
        let mut db = self.database.db();
        record(&mut db, output)
            .await
            .map_err(failure::<OutputFileError>(
                self.database.path(),
                t!(
                    super::super::strings::OPERATION_RECORD_OUTPUT_FILE,
                    id = format!("{:?}", output.id)
                )
                .to_string(),
            ))
    }

    pub(crate) async fn output_file(
        &self,
        id: &OutputFileId,
    ) -> Result<Option<OutputFile>, OutputFileError> {
        let mut db = self.database.db();
        read(&mut db, id).await.map_err(failure::<OutputFileError>(
            self.database.path(),
            t!(
                super::super::strings::OPERATION_READ_OUTPUT_FILE,
                id = format!("{id:?}")
            )
            .to_string(),
        ))
    }

    pub(crate) async fn latest(&self) -> Result<Option<OutputFile>, OutputFileError> {
        let mut db = self.database.db();
        let rows = OutputFileRow::all()
            .exec(&mut db)
            .await
            .map_err(failure::<OutputFileError>(
                self.database.path(),
                t!(
                    super::super::strings::OPERATION_READ_OUTPUT_FILE,
                    id = "latest"
                )
                .to_string(),
            ))?;
        Ok(rows
            .into_iter()
            .max_by_key(|row| row.created_at_ms)
            .map(Into::into))
    }

    pub(crate) async fn update_byte_count(
        &self,
        id: &OutputFileId,
        bytes: i64,
    ) -> Result<(), OutputFileError> {
        let mut db = self.database.db();
        OutputFileRow::filter_by_output_file_id(id.as_str())
            .update()
            .byte_count(bytes)
            .exec(&mut db)
            .await
            .map_err(failure::<OutputFileError>(
                self.database.path(),
                t!(
                    super::super::strings::OPERATION_RECORD_OUTPUT_FILE,
                    id = format!("{id:?}")
                )
                .to_string(),
            ))?;
        Ok(())
    }
}

async fn record(db: &mut toasty::Db, output: &OutputFile) -> toasty::Result<()> {
    toasty::create!(OutputFileRow {
        output_file_id: output.id.as_str(),
        path: output.path.as_str(),
        byte_count: output.byte_count.0,
        created_at_ms: output.created_at,
    })
    .exec(db)
    .await?;
    Ok(())
}

async fn read(db: &mut toasty::Db, id: &OutputFileId) -> toasty::Result<Option<OutputFile>> {
    let row = OutputFileRow::filter_by_output_file_id(id.as_str())
        .exec(db)
        .await?
        .into_iter()
        .next();
    Ok(row.map(Into::into))
}

impl From<OutputFileRow> for OutputFile {
    fn from(row: OutputFileRow) -> Self {
        Self {
            id: OutputFileId::trusted(row.output_file_id),
            path: row.path,
            byte_count: ByteCount(row.byte_count),
            created_at: row.created_at_ms,
        }
    }
}
