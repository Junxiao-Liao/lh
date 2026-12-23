use rust_i18n::t;
use std::{
    fs,
    path::Path,
    sync::{Arc, atomic::AtomicBool},
};

use crate::extensions::{capability::registration::Registration, lua::ExtensionRuntime};

use super::{
    staging::validate_staged_extension,
    types::{InstallError, InstallScope, VerifyReport},
};

pub(crate) async fn verify_extension_directory(
    directory: &Path,
    is_project: bool,
) -> Result<VerifyReport, InstallError> {
    let scope = if is_project {
        InstallScope::Project
    } else {
        InstallScope::User
    };
    let dir_clone = directory.to_path_buf();
    let (manifest, entry_info) = tokio::task::spawn_blocking(move || {
        if !dir_clone.exists() {
            return Err(InstallError::SourceNotFound(dir_clone));
        }
        if !dir_clone.is_dir() {
            return Err(InstallError::NotADirectory(dir_clone));
        }
        let manifest = validate_staged_extension(&dir_clone, scope)?;
        let entry_info = if let Some(entry) = &manifest.entry {
            let entry_path = dir_clone.join(entry);
            let entry_source =
                fs::read_to_string(&entry_path).map_err(|error| InstallError::Io {
                    operation: t!(crate::extensions::strings::INSTALL_OP_READ_VERIFY_ENTRY),
                    path: entry_path.clone(),
                    detail: error.to_string(),
                })?;
            Some((entry_path, entry_source))
        } else {
            None
        };
        Ok((manifest, entry_info))
    })
    .await
    .map_err(|error| InstallError::Io {
        operation: t!(crate::extensions::strings::INSTALL_OP_VERIFY_EXTENSION_DIRECTORY),
        path: directory.to_path_buf(),
        detail: error.to_string(),
    })??;

    let mut tools = Vec::new();
    let mut commands = Vec::new();
    let mut hooks = Vec::new();
    let mut catalog_readers = Vec::new();
    if let Some((entry_path, entry_source)) = entry_info {
        let chunk_name = format!("@{}", entry_path.display());
        let (_runtime, registrations) = ExtensionRuntime::load_named(
            &chunk_name,
            &entry_source,
            manifest.kinds.clone(),
            manifest.primitives.clone(),
            !manifest.config_keys.is_empty(),
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .map_err(|error| InstallError::VerifyFailed {
            name: manifest.name.clone(),
            detail: error.to_string(),
        })?;

        for registration in registrations {
            match registration {
                Registration::Tool(tool) => {
                    tools.push(format!("{} (role={})", tool.name, tool.role.as_str()));
                }
                Registration::Command(command) => commands.push(command.name),
                Registration::Hook(hook) => hooks.push(hook.hook.as_str().to_owned()),
                Registration::CatalogReader(reader) => catalog_readers.push(reader.name),
            }
        }
    }

    Ok(VerifyReport {
        name: manifest.name,
        version: manifest.version,
        directory: directory.to_path_buf(),
        primitives: manifest
            .primitives
            .iter()
            .map(|p| p.as_str().to_owned())
            .collect(),
        kinds: manifest
            .kinds
            .iter()
            .map(|k| k.as_str().to_owned())
            .collect(),
        tools,
        commands,
        hooks,
        catalog_readers,
        provider_id: manifest.provider.map(|p| p.id),
        config_keys: manifest.config_keys.into_iter().map(|k| k.name).collect(),
        secrets: manifest.secrets.into_iter().map(|s| s.name).collect(),
    })
}
