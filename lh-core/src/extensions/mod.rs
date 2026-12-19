pub mod capability;
pub mod config_keys;
pub mod install;
pub mod lua;
pub mod manifest;
pub mod tool;

mod error;
mod loader;
mod strings;

pub use config_keys::{config_keys, extension_config_key_name};
pub use error::ExtensionError;
pub use install::{
    CopyResult, GitSource, InstallError, InstallRecord, InstallScope, InstallSource,
    InstallSourceKind, InstallStore, ListedExtension, ScaffoldFile, ScaffoldPlan,
    StarterExtensionSpec, SyncEntry, VerifyReport,
};
pub use loader::{
    FailClosedTrust, LoadedExtension, LoadedExtensions, ScriptedExtension, TrustDecider,
};
pub use manifest::{ConfigKeyDecl, SecretDecl};
pub use tool::ExtensionManagerTool;

pub(crate) use loader::load;

pub(crate) fn register_project(models: &mut toasty::ModelSet) {
    manifest::trust::register(models);
    install::register(models);
}

pub(crate) fn register_user(models: &mut toasty::ModelSet) {
    install::register(models);
}
