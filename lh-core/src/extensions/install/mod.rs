mod operations;
mod orm;
mod scaffold_plan;
mod scaffold_write;
mod source;
mod store;
mod types;

pub use operations::{install_extension, list_extensions, remove_extension};
pub use scaffold_plan::plan_scaffold;
pub use scaffold_write::write_scaffold;
pub use source::{parse_install_source, validate_extension_name};
pub use store::InstallStore;
pub use types::{
    GitSource, InstallError, InstallRecord, InstallScope, InstallSource, InstallSourceKind,
    ListedExtension, ScaffoldFile, ScaffoldPlan,
};

pub(crate) use orm::register;
