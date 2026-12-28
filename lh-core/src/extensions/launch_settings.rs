use std::path::PathBuf;

use super::{
    LoadedExtension,
    error::ExtensionError,
    manifest::{ConfigKeyDecl, discovery::SourceKind},
};
use crate::provider::{CompatibleService, formats};

pub const EXTENSIONS_VARIABLE: &str = "LH_EXTENSIONS";
pub const PROVIDERS_VARIABLE: &str = "LH_PROVIDERS";

pub fn config_variable(extension_name: &str, config_name: &str) -> String {
    format!(
        "LH_CONFIG_{}_{}",
        extension_name.to_ascii_uppercase().replace('-', "_"),
        config_name.to_ascii_uppercase().replace('-', "_")
    )
}

fn text_of(variable: &str) -> Option<String> {
    std::env::var(variable)
        .ok()
        .filter(|text| !text.trim().is_empty())
}

pub(super) fn switched_on_at_launch() -> Vec<String> {
    text_of(EXTENSIONS_VARIABLE)
        .iter()
        .flat_map(|names| names.split(','))
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .collect()
}

pub(super) fn with_launch_defaults(
    extension_name: &str,
    config_keys: &[ConfigKeyDecl],
) -> Vec<ConfigKeyDecl> {
    config_keys
        .iter()
        .map(|decl| ConfigKeyDecl {
            default: text_of(&config_variable(extension_name, &decl.name))
                .or_else(|| decl.default.clone()),
            ..decl.clone()
        })
        .collect()
}

pub(super) fn providers_of_launch() -> Vec<Result<LoadedExtension, ExtensionError>> {
    let Some(text) = text_of(PROVIDERS_VARIABLE) else {
        return Vec::new();
    };
    match serde_json::from_str::<Vec<CompatibleService>>(&text) {
        Ok(services) => services.iter().map(provider_of_launch).collect(),
        Err(error) => vec![Err(ExtensionError::Load {
            name: PROVIDERS_VARIABLE.to_owned(),
            detail: error.to_string(),
        })],
    }
}

fn provider_of_launch(service: &CompatibleService) -> Result<LoadedExtension, ExtensionError> {
    if formats::resolve(&service.format).is_none() {
        return Err(ExtensionError::Load {
            name: service.id.clone(),
            detail: rust_i18n::t!(
                super::strings::VALIDATION_UNKNOWN_FORMAT,
                format = service.format.as_str()
            )
            .to_string(),
        });
    }
    Ok(LoadedExtension {
        name: service.id.clone(),
        version: String::new(),
        description: service.name.clone(),
        directory: PathBuf::new(),
        source: SourceKind::Explicit,
        default_enabled: true,
        enabled: true,
        enabled_scope: None,
        scripted: None,
        provider: Some(service.declaration()),
        config_keys: Vec::new(),
        secrets: Vec::new(),
    })
}
