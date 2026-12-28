use std::collections::BTreeSet;

use lh_core::api::extensions::{PROVIDERS_VARIABLE, parse_extension_manifest};
use lh_core::api::models::{
    Credential, FORMATS_OF_COMPATIBLE_SERVICES, ProviderDeclaration, Secret, auth_headers,
};
use reqwest::Url;
use serde_json::{Map, Value, json};

use crate::ext::OFFICIAL_EXTENSIONS;

pub(super) const PROVIDERS_META: &str = "acpc/providers";
pub(super) const OWN_PROVIDERS_META: &str = "acpc/ownProviders";
pub(super) const PLACE_OF_THE_KEY: &str = "{key}";

pub(super) fn announced_providers() -> Value {
    OFFICIAL_EXTENSIONS
        .iter()
        .filter_map(|extension| parse_extension_manifest(extension.manifest).ok()?.provider)
        .filter_map(|declaration| announcement(&declaration))
        .collect()
}

pub(super) fn how_to_add_providers() -> Value {
    json!({
        "variable": PROVIDERS_VARIABLE,
        "formats": FORMATS_OF_COMPATIBLE_SERVICES,
    })
}

fn announcement(declaration: &ProviderDeclaration) -> Option<Value> {
    let variable = declaration.auth.env_var_name(&declaration.id)?;
    let origins: BTreeSet<String> = [
        Some(&declaration.base_url),
        declaration.catalog_url.as_ref(),
    ]
    .into_iter()
    .flatten()
    .filter_map(|address| Some(Url::parse(address).ok()?.origin().ascii_serialization()))
    .collect();
    Some(json!({
        "id": declaration.id,
        "name": declaration.display_name.as_ref().unwrap_or(&declaration.id),
        "variable": variable,
        "origins": origins,
        "modelsStartWith": format!("{}/", declaration.id),
        "keyPage": declaration.key_page,
        "keyCheck": key_check(declaration),
    }))
}

fn key_check(declaration: &ProviderDeclaration) -> Option<Value> {
    let address = declaration
        .key_check_url
        .as_ref()
        .or(declaration.catalog_url.as_ref())?;
    let credential = Credential::ApiKey {
        api_key: Secret::new(PLACE_OF_THE_KEY.to_owned()),
    };
    let headers: Map<String, Value> = auth_headers(declaration, &credential)
        .into_iter()
        .map(|(name, value)| (name, Value::String(value)))
        .collect();
    Some(json!({ "address": address, "headers": headers }))
}
