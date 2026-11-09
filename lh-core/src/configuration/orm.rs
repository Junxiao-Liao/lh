use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

#[derive(Debug, Model)]
#[table = "configuration"]
pub(super) struct ConfigurationRow {
    #[key]
    pub(super) key: String,
    pub(super) value: String,
    pub(super) updated_at_ms: TimestampMs,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    ConfigurationRow::register(set);
}
