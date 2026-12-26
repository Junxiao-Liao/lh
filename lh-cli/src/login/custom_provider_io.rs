use std::{fs, path::PathBuf};

use super::custom_provider::CustomProviderPlan;

fn belongs_to_another_extension(plan: &CustomProviderPlan) -> bool {
    plan.directory.exists()
        && fs::read_to_string(plan.directory.join("main.lua"))
            .map_or(true, |entry| entry != plan.entry_lua)
}

pub fn write_custom_provider(plan: &CustomProviderPlan) -> Result<PathBuf, String> {
    if belongs_to_another_extension(plan) {
        return Err(rust_i18n::t!(
            "login.error_provider_exists",
            id = plan.id.as_str(),
            path = plan.directory.display().to_string()
        )
        .to_string());
    }
    fs::create_dir_all(&plan.directory).map_err(|error| {
        rust_i18n::t!(
            "login.error_create_ext_dir",
            path = plan.directory.display().to_string(),
            error = error.to_string()
        )
        .to_string()
    })?;
    let manifest_path = plan.directory.join("extension.toml");
    lh_core::api::project_state::write_atomic(&manifest_path, plan.manifest_toml.as_bytes())
        .map_err(|error| {
            rust_i18n::t!(
                "login.error_write_file",
                path = manifest_path.display().to_string(),
                error = error.to_string()
            )
            .to_string()
        })?;
    let entry_path = plan.directory.join("main.lua");
    lh_core::api::project_state::write_atomic(&entry_path, plan.entry_lua.as_bytes()).map_err(
        |error| {
            rust_i18n::t!(
                "login.error_write_file",
                path = entry_path.display().to_string(),
                error = error.to_string()
            )
            .to_string()
        },
    )?;
    Ok(plan.directory.clone())
}
