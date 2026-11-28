mod archive;
mod fetch;
mod plan;
mod replace;
mod run;
pub mod strings;
mod types;

pub use run::{run_uninstall, run_update};
pub use types::{
    ReleaseVariant, UninstallOptions, UninstallOutcome, UpdateError, UpdateOptions, UpdateOutcome,
    current_variant, current_version, version_line,
};
