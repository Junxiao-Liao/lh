mod diff;
mod listing;
mod mutate;
mod orm;
mod scaffold_plan;
mod scaffold_write;
mod source;
mod source_files;
mod staging;
mod store;
mod sync_revert;
mod types;
mod verify;

pub(crate) use listing::{list_extensions, locate_extension};
pub(crate) use mutate::{
    InstallExtensionParams, copy_extension, install_extension, remove_extension,
};
pub(crate) use scaffold_plan::plan_starter_scaffold;
pub(crate) use scaffold_write::write_scaffold;
pub(crate) use staging::scope_directory;
pub use store::InstallStore;
pub(crate) use sync_revert::{
    SyncExtensionsParams, diff_extension, revert_extension, sync_extensions,
};
pub use types::{
    CopyResult, GitSource, InstallError, InstallRecord, InstallScope, InstallSource,
    InstallSourceKind, InstalledExtension, ListedExtension, ScaffoldFile, ScaffoldPlan,
    StarterExtensionSpec, SyncEntry, SyncOutcome, VerifyReport,
};
pub(crate) use verify::verify_extension_directory;

pub(crate) use orm::register;
