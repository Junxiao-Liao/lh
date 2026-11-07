use super::super::schema::OutputFileRow;
use super::types::{ByteCount, OutputFile, OutputFileId};

pub(crate) async fn record(db: &mut toasty::Db, output: &OutputFile) -> toasty::Result<()> {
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

pub(crate) async fn read(
    db: &mut toasty::Db,
    id: &OutputFileId,
) -> toasty::Result<Option<OutputFile>> {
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
