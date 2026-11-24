use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

#[derive(Debug, Model)]
#[table = "extension_installs"]
pub(super) struct ExtensionInstallRow {
    #[key]
    pub(super) extension_name: String,
    pub(super) source_kind: String,
    pub(super) source_spec: String,
    pub(super) git_repo: Option<String>,
    pub(super) git_ref: Option<String>,
    pub(super) git_commit: Option<String>,
    pub(super) installed_at_ms: TimestampMs,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    ExtensionInstallRow::register(set);
}
