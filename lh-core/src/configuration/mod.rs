//! The configuration engine: scoped stores, effective resolution and the
//! explicit-scope write capability. Features register their keys through the
//! key trait; the engine stores validated text and names no feature's types.
//! The project/global choice is frontend policy and lives in `lh-cli`.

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

/// The engine owns no keys of its own; features register theirs through the
/// key trait and the composition root assembles the set.
pub fn config_keys() -> Vec<KeyEntry> {
    Vec::new()
}

/// Dynamic key families follow the same rule: features register theirs and
/// the composition root assembles the set.
pub fn config_families() -> Vec<KeyFamily> {
    Vec::new()
}
pub use registration::{ConfigurationKey, FamilyField, KeyEntry, KeyFamily};
pub use shared::SharedConfiguration;
pub use snapshot::Configuration;
pub use types::WriteScope;
pub use writer::ConfigurationWriter;

pub(crate) use orm::register;
