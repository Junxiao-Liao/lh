use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

#[derive(Debug, Model)]
#[table = "child_run"]
pub(super) struct ChildRunRow {
    #[key]
    pub(super) child_id: String,
    pub(super) backend: String,
    pub(super) agent: String,
    pub(super) label: String,
    pub(super) disposition: String,
    pub(super) state: String,
    pub(super) model: String,
    pub(super) native_session_id: Option<String>,
    pub(super) created_at_ms: TimestampMs,
    pub(super) started_at_ms: Option<TimestampMs>,
    pub(super) ended_at_ms: Option<TimestampMs>,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    ChildRunRow::register(set);
}