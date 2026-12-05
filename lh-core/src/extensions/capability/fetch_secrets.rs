use std::collections::HashMap;

use crate::{
    extensions::manifest::SecretDecl,
    provider::{Credential, CredentialStore},
};

use super::fetch_policy::{
    default_secret_env_var, extension_secret_provider_id, host_matches_allowlist,
};

pub(super) async fn substitute_secrets(
    extension_name: &str,
    target_host: &str,
    input: &str,
    secrets: &[SecretDecl],
    credentials: Option<&CredentialStore>,
    cache: &mut HashMap<String, String>,
    redacted: &mut Vec<String>,
) -> Result<(String, bool), String> {
    let mut result = String::with_capacity(input.len());
    let mut rest = input;
    let mut substituted = false;

    while let Some(start) = rest.find("{{secret:") {
        result.push_str(&rest[..start]);
        let after_prefix = &rest[start + "{{secret:".len()..];
        let Some(end) = after_prefix.find("}}") else {
            return Err("unclosed {{secret:...}} placeholder".to_owned());
        };
        let secret_name = after_prefix[..end].trim();
        let decl = secrets
            .iter()
            .find(|decl| decl.name == secret_name)
            .ok_or_else(|| {
                format!("extension {extension_name} referenced undeclared secret {secret_name}")
            })?;
        if !host_matches_allowlist(target_host, &decl.hosts) {
            return Err(format!(
                "secret {secret_name} is not allowed for host {target_host}"
            ));
        }
        let secret_value = if let Some(cached) = cache.get(secret_name) {
            cached.clone()
        } else {
            let resolved = resolve_extension_secret(extension_name, decl, credentials).await?;
            if !resolved.is_empty() && !redacted.iter().any(|existing| existing == &resolved) {
                redacted.push(resolved.clone());
            }
            cache.insert(secret_name.to_owned(), resolved.clone());
            resolved
        };
        result.push_str(&secret_value);
        substituted = true;
        rest = &after_prefix[end + 2..];
    }
    result.push_str(rest);
    Ok((result, substituted))
}

async fn resolve_extension_secret(
    extension_name: &str,
    decl: &SecretDecl,
    credentials: Option<&CredentialStore>,
) -> Result<String, String> {
    let store_provider = extension_secret_provider_id(extension_name);
    if let Some(store) = credentials
        && let Ok(Some(Credential::ApiKey { api_key })) =
            store.get(&store_provider, &decl.name).await
    {
        return Ok(api_key.expose().to_owned());
    }
    let env_name = decl
        .env_var
        .clone()
        .unwrap_or_else(|| default_secret_env_var(extension_name, &decl.name));
    if let Ok(value) = std::env::var(&env_name)
        && !value.is_empty()
    {
        return Ok(value);
    }
    Err(format!(
        "secret {} for extension {extension_name} is not configured (set in auth store or {env_name})",
        decl.name
    ))
}
