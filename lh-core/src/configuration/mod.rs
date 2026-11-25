mod error;
mod orm;
mod registration;
mod resolution;
mod shared;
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
pub use registration::{ConfigurationKey, FamilyField, KeyEntry, KeyFamily};
pub use shared::SharedConfiguration;
pub use snapshot::Configuration;
pub use types::WriteScope;
pub use writer::ConfigurationWriter;

pub(crate) use orm::register;
