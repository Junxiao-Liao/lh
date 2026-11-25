mod diff;
mod operations;
mod orm;
mod scaffold_plan;
mod scaffold_write;
mod source;
mod store;
mod types;

pub use operations::{
    copy_extension, diff_extension, install_extension, list_extensions, locate_extension,
    remove_extension, revert_extension, scope_directory, scope_overrides_directory,
    sync_extensions, verify_extension_directory,
};
pub use scaffold_plan::plan_scaffold;
pub use scaffold_write::write_scaffold;
pub use source::{parse_install_source, validate_extension_name};
pub use store::InstallStore;
pub use types::{
    CopyResult, GitSource, InstallError, InstallRecord, InstallScope, InstallSource,
    InstallSourceKind, ListedExtension, ScaffoldFile, ScaffoldPlan, SyncEntry, VerifyReport,
};

pub(crate) use orm::register;
