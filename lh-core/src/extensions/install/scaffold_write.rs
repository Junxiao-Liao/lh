use rust_i18n::t;
use std::fs;

use super::types::{InstallError, ScaffoldPlan};

pub(crate) fn write_scaffold(plan: &ScaffoldPlan) -> Result<(), InstallError> {
    if plan.directory.exists() {
        return Err(InstallError::TargetExists(plan.directory.clone()));
    }
    fs::create_dir_all(&plan.directory).map_err(|error| InstallError::Io {
        operation: t!(crate::extensions::strings::INSTALL_OP_CREATE_EXTENSION_DIRECTORY),
        path: plan.directory.clone(),
        detail: error.to_string(),
    })?;
    for file in &plan.files {
        let path = plan.directory.join(file.relative_path);
        crate::project_state::write_atomic(&path, file.contents.as_bytes()).map_err(|error| {
            InstallError::Io {
                operation: t!(crate::extensions::strings::INSTALL_OP_WRITE_SCAFFOLD_FILE),
                path,
                detail: error.to_string(),
            }
        })?;
    }
    Ok(())
}
