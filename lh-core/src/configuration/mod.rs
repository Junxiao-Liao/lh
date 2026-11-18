//! The configuration engine: scoped stores, effective resolution and the
//! explicit-scope write capability. Features register their keys through the
//! key trait; the engine stores validated text and names no feature's types.
//! The project/global choice is frontend policy and lives in `lh-cli`.

mod error;
mod keys;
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
pub use keys::{
    SubagentsDefaultModelKey, SubagentsGeneralEnabledKey, SubagentsMaxConcurrentKey,
    SubagentsModelsExploreKey, SubagentsModelsGeneralKey, config_keys,
};
pub use registration::{ConfigurationKey, KeyEntry};
pub use shared::SharedConfiguration;
pub use snapshot::Configuration;
pub use types::WriteScope;
pub use writer::ConfigurationWriter;

pub(crate) use orm::register;
