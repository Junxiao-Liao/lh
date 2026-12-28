pub(crate) mod capability;
pub(crate) mod config_keys;
pub(crate) mod install;
pub(crate) mod lua;
pub(crate) mod manifest;
pub(crate) mod state;

mod error;
mod launch_settings;
mod loader;
mod strings;

pub use config_keys::{
    ConfigValidationIssue, extension_config_key_name, validate_config_field_value,
    validate_extension_config,
};
pub(crate) use config_keys::{config_keys, remove_tools_disabled_by_config};
pub use error::ExtensionError;
pub use install::{
    CopyResult, GitSource, InstallError, InstallRecord, InstallScope, InstallSource,
    InstallSourceKind, InstallStore, InstalledExtension, ListedExtension, ScaffoldFile,
    ScaffoldPlan, StarterExtensionSpec, SyncEntry, SyncOutcome, VerifyReport,
};
pub use launch_settings::{EXTENSIONS_VARIABLE, PROVIDERS_VARIABLE, config_variable};
pub use loader::{
    FailClosedTrust, LoadedExtension, LoadedExtensions, ScriptedExtension, TrustDecider,
};
pub use manifest::{ConfigKeyDecl, SecretDecl, WebServiceDecl, WebServiceKeyCheck};
pub use state::{
    ExtensionActivationSource, ExtensionStateError, ExtensionStateRecord, ExtensionStateStore,
};

pub(crate) use loader::{LoadRequest, load, with_own_states};

pub(crate) fn register_project(models: &mut toasty::ModelSet) {
    manifest::trust::register(models);
    install::register(models);
    state::register(models);
}

pub(crate) fn register_user(models: &mut toasty::ModelSet) {
    install::register(models);
    state::register(models);
}
