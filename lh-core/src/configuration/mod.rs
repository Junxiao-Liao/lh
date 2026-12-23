mod error;
mod orm;
mod registration;
mod resolution;
mod shared_configuration;
mod snapshot;
mod store;
mod strings;
mod types;
mod writer;

pub use error::ConfigurationError;

pub fn config_keys() -> Vec<KeyEntry> {
    Vec::new()
}

pub fn config_families() -> Vec<KeyFamily> {
    Vec::new()
}

pub fn extension_config_key_name(extension_name: &str, key_name: &str) -> String {
    format!("ext.{extension_name}.{key_name}")
}
pub use registration::{ConfigurationKey, FamilyField, KeyEntry, KeyFamily};
pub use shared_configuration::SharedConfiguration;
pub use snapshot::Configuration;
pub use types::WriteScope;
pub use writer::ConfigurationWriter;

pub(crate) use orm::register;
