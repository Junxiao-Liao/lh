use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

use super::store::ExtensionActivationSource;

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum ExtensionActivationSourceRow {
    #[column(variant = "official")]
    Official,
    #[column(variant = "user")]
    User,
    #[column(variant = "project")]
    Project,
}

impl From<ExtensionActivationSource> for ExtensionActivationSourceRow {
    fn from(source: ExtensionActivationSource) -> Self {
        match source {
            ExtensionActivationSource::Official => Self::Official,
            ExtensionActivationSource::User => Self::User,
            ExtensionActivationSource::Project => Self::Project,
        }
    }
}

impl From<ExtensionActivationSourceRow> for ExtensionActivationSource {
    fn from(row: ExtensionActivationSourceRow) -> Self {
        match row {
            ExtensionActivationSourceRow::Official => Self::Official,
            ExtensionActivationSourceRow::User => Self::User,
            ExtensionActivationSourceRow::Project => Self::Project,
        }
    }
}

#[derive(Debug, Model)]
#[table = "extension_state"]
pub(super) struct ExtensionStateRow {
    #[key]
    pub(super) ext_name: String,
    pub(super) enabled: bool,
    pub(super) source_kind: ExtensionActivationSourceRow,
    pub(super) updated_at_ms: TimestampMs,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    ExtensionStateRow::register(set);
}
