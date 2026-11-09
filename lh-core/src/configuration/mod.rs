//! The configuration engine: scoped stores, effective resolution and the
//! interactive frontend's editor. Features register their keys through the
//! key trait; the engine stores validated text and names no feature's types.

mod editor;
mod error;
mod keys;
mod orm;
mod registration;
mod resolution;
mod snapshot;
mod store;
mod strings;
mod types;

pub use editor::ConfigurationEditor;
pub use error::ConfigurationError;
pub use keys::{
    SubagentsDefaultModelKey, SubagentsGeneralEnabledKey, SubagentsMaxConcurrentKey,
    SubagentsModelsExploreKey, SubagentsModelsGeneralKey, config_keys,
};
pub use registration::{ConfigurationKey, KeyEntry};
pub use snapshot::Configuration;
pub use types::{ScopeChoice, WriteScope};

pub(crate) use orm::register;
