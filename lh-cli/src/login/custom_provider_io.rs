use std::{fs, path::PathBuf};

use super::custom_provider::CustomProviderPlan;

pub fn write_custom_provider(plan: &CustomProviderPlan) -> Result<PathBuf, String> {
    fs::create_dir_all(&plan.directory).map_err(|error| {
        format!(
            "failed to create extension directory {}: {error}",
            plan.directory.display()
        )
    })?;
    let manifest_path = plan.directory.join("extension.toml");
    fs::write(&manifest_path, &plan.manifest_toml).map_err(|error| {
        format!("failed to write {}: {error}", manifest_path.display())
    })?;
    let entry_path = plan.directory.join("main.lua");
    fs::write(&entry_path, &plan.entry_lua).map_err(|error| {
        format!("failed to write {}: {error}", entry_path.display())
    })?;
    Ok(plan.directory.clone())
}
