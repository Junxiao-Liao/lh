mod error;
mod ignored_setting;
mod orm;
mod quiet_keys;
mod registration;
mod resolution;
mod shared_configuration;
mod snapshot;
mod storage_keys;
mod store;
mod strings;
mod types;
mod writer;

pub use error::ConfigurationError;
pub use ignored_setting::{IgnoredReason, IgnoredSetting};

pub(crate) fn config_keys() -> Vec<KeyEntry> {
    storage_keys::config_keys()
}

pub(crate) fn config_families() -> Vec<KeyFamily> {
    Vec::new()
}

pub fn extension_config_key_name(extension_name: &str, key_name: &str) -> String {
    format!("ext.{extension_name}.{key_name}")
}
pub use registration::{ConfigurationKey, FamilyField, KeyEntry, KeyFamily};
pub use shared_configuration::SharedConfiguration;
pub use snapshot::Configuration;
pub use storage_keys::{
    StorageMaxProjectBytesKey, StorageMaxSessionAgeDaysKey, StorageMaxSessionsPerProjectKey,
    resolve_storage_policy,
};
pub use types::WriteScope;
pub use writer::ConfigurationWriter;

pub(crate) use orm::register;
