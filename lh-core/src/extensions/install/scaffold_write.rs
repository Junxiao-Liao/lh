use std::fs;

use super::types::{InstallError, ScaffoldPlan};

pub fn write_scaffold(plan: &ScaffoldPlan) -> Result<(), InstallError> {
    if plan.directory.exists() {
        return Err(InstallError::TargetExists(plan.directory.clone()));
    }
    fs::create_dir_all(&plan.directory).map_err(|error| InstallError::Io {
        operation: "create extension directory",
        path: plan.directory.clone(),
        detail: error.to_string(),
    })?;
    for file in &plan.files {
        let path = plan.directory.join(file.relative_path);
        fs::write(&path, &file.contents).map_err(|error| InstallError::Io {
            operation: "write scaffold file",
            path,
            detail: error.to_string(),
        })?;
    }
    Ok(())
}
