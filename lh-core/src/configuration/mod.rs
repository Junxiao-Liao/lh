//! Configuration keys, scoped stores, effective resolution and the interactive
//! frontend's editor.

mod editor;
mod error;
mod key;
mod orm;
mod resolution;
mod snapshot;
mod store;
mod strings;
mod types;
mod value;

pub use editor::ConfigurationEditor;
pub use error::ConfigurationError;
pub use key::ConfigurationKey;
pub use snapshot::Configuration;
pub use types::{ScopeChoice, WriteScope};
pub use value::ConfigurationValue;

pub(crate) use orm::register;
