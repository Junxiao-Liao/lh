use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

use super::types::InstallSourceKind;

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum InstallSourceKindRow {
    #[column(variant = "git")]
    Git,
    #[column(variant = "local")]
    Local,
}

impl From<InstallSourceKind> for InstallSourceKindRow {
    fn from(kind: InstallSourceKind) -> Self {
        match kind {
            InstallSourceKind::Git => Self::Git,
            InstallSourceKind::Local => Self::Local,
        }
    }
}

impl From<InstallSourceKindRow> for InstallSourceKind {
    fn from(row: InstallSourceKindRow) -> Self {
        match row {
            InstallSourceKindRow::Git => Self::Git,
            InstallSourceKindRow::Local => Self::Local,
        }
    }
}

#[derive(Debug, Model)]
#[table = "extension_installs"]
pub(super) struct ExtensionInstallRow {
    #[key]
    pub(super) extension_name: String,
    pub(super) source_kind: InstallSourceKindRow,
    pub(super) source_spec: String,
    pub(super) git_repo: Option<String>,
    pub(super) git_ref: Option<String>,
    pub(super) git_commit: Option<String>,
    pub(super) installed_at_ms: TimestampMs,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    ExtensionInstallRow::register(set);
}
