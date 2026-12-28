use std::collections::{BTreeMap, BTreeSet};

use lh_core::api::extensions::{
    EXTENSIONS_VARIABLE, ExtensionManifest, SecretDecl, WebServiceKeyCheck, config_variable,
    default_secret_env_var, parse_extension_manifest,
};
use reqwest::Url;
use serde_json::{Value, json};

use super::announced_providers::PLACE_OF_THE_KEY;
use crate::ext::OFFICIAL_EXTENSIONS;

pub(super) const WEB_SERVICES_META: &str = "acpc/webServices";
const ADDRESS: &str = "url";

pub(super) fn announced_web_services() -> Value {
    let manifests: Vec<_> = OFFICIAL_EXTENSIONS
        .iter()
        .filter_map(|extension| parse_extension_manifest(extension.manifest).ok())
        .collect();
    let mut services: BTreeMap<&str, Vec<&ExtensionManifest>> = BTreeMap::new();
    for manifest in &manifests {
        if let Some(service) = &manifest.web_service {
            services.entry(&service.name).or_default().push(manifest);
        }
    }
    services
        .into_iter()
        .map(|(name, manifests)| announcement(name, &manifests))
        .collect()
}

fn announcement(name: &str, manifests: &[&ExtensionManifest]) -> Value {
    let addresses = || {
        manifests.iter().flat_map(|manifest| {
            manifest
                .config_keys
                .iter()
                .filter(|setting| setting.value_type == ADDRESS)
                .map(move |setting| (manifest.name.as_str(), setting))
        })
    };
    let origins: BTreeSet<String> = addresses()
        .filter_map(|(_, setting)| Url::parse(setting.default.as_ref()?).ok())
        .map(|address| address.origin().ascii_serialization())
        .collect();
    let address_variables: Vec<_> = addresses()
        .filter(|(_, setting)| setting.required && setting.default.is_none())
        .map(|(extension, setting)| config_variable(extension, &setting.name))
        .collect();
    let key_variables: Vec<_> = manifests
        .iter()
        .flat_map(|manifest| {
            manifest
                .secrets
                .iter()
                .map(move |secret| (manifest, secret))
        })
        .filter(|(_, secret)| secret.required)
        .map(|(manifest, secret)| variable_of(&manifest.name, secret))
        .collect();
    let extensions: Vec<_> = manifests.iter().map(|manifest| &manifest.name).collect();
    let service = manifests
        .iter()
        .find_map(|manifest| manifest.web_service.as_ref());
    json!({
        "id": id_from(name),
        "name": name,
        "switchVariable": EXTENSIONS_VARIABLE,
        "extensions": extensions,
        "origins": origins,
        "addressVariables": address_variables,
        "keyVariables": key_variables,
        "keyPage": service.and_then(|service| service.key_page.as_ref()),
        "keyCheck": service.and_then(|service| service.key_check.as_ref()).map(key_check),
    })
}

fn id_from(name: &str) -> String {
    let lowercase = name.to_lowercase();
    lowercase
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

fn variable_of(extension: &str, secret: &SecretDecl) -> String {
    secret
        .env_var
        .clone()
        .unwrap_or_else(|| default_secret_env_var(extension, &secret.name))
}

fn key_check(check: &WebServiceKeyCheck) -> Value {
    json!({
        "address": check.address,
        "headers": { check.header.as_str(): format!("{}{PLACE_OF_THE_KEY}", check.before_key) },
    })
}
