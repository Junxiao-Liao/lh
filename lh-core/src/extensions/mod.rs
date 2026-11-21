pub mod capability;
pub mod lua;
pub mod manifest;

mod error;
mod loader;
mod strings;

pub use error::ExtensionError;
pub use loader::{FailClosedTrust, LoadedExtension, LoadedExtensions, TrustDecider};

pub(crate) use loader::load;

pub(crate) fn register_project(models: &mut toasty::ModelSet) {
    manifest::trust::register(models);
}