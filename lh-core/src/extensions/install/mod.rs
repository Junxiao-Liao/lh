mod diff;
mod listing;
mod mutate;
mod orm;
mod scaffold_plan;
mod scaffold_write;
mod source;
mod staging;
mod store;
mod sync_revert;
mod types;
mod verify;

pub use listing::{list_extensions, locate_extension};
pub use mutate::{copy_extension, install_extension, remove_extension};
pub use scaffold_plan::{plan_scaffold, plan_starter_scaffold};
pub use scaffold_write::write_scaffold;
pub use source::validate_extension_name;
pub use staging::{scope_directory, scope_overrides_directory};
pub use store::InstallStore;
pub use sync_revert::{diff_extension, revert_extension, sync_extensions};
pub use types::{
    CopyResult, GitSource, InstallError, InstallRecord, InstallScope, InstallSource,
    InstallSourceKind, ListedExtension, ScaffoldFile, ScaffoldPlan, StarterExtensionSpec,
    SyncEntry, VerifyReport,
};
pub use verify::verify_extension_directory;

pub(crate) use orm::register;
