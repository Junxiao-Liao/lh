use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

#[derive(Debug, Model)]
#[table = "output_file"]
pub(super) struct OutputFileRow {
    #[key]
    pub(super) output_file_id: String,
    #[unique]
    pub(super) path: String,
    pub(super) byte_count: i64,
    pub(super) created_at_ms: TimestampMs,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    OutputFileRow::register(set);
}
