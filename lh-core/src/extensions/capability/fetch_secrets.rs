use rust_i18n::t;
use std::collections::HashMap;

use crate::{
    extensions::manifest::SecretDecl,
    provider::{Credential, CredentialStore},
};

use super::fetch_policy::{
    default_secret_env_var, extension_secret_provider_id, host_matches_allowlist,
};

pub(super) enum SecretSubstitutionError {
    Missing(String),
    Fatal(String),
}

impl SecretSubstitutionError {
    pub(super) fn into_message(self) -> String {
        match self {
            Self::Missing(message) | Self::Fatal(message) => message,
        }
    }
}

pub(super) struct SecretSubstitutionContext<'a> {
    pub(super) extension_name: &'a str,
    pub(super) target_host: &'a str,
    pub(super) configured_base_host: Option<&'a str>,
    pub(super) secrets: &'a [SecretDecl],
    pub(super) credentials: Option<&'a CredentialStore>,
}

pub(super) async fn substitute_secrets(
    context: &SecretSubstitutionContext<'_>,
    input: &str,
    cache: &mut HashMap<String, String>,
    redacted: &mut Vec<String>,
) -> Result<(String, bool), SecretSubstitutionError> {
    let SecretSubstitutionContext {
        extension_name,
        target_host,
        configured_base_host,
        secrets,
        credentials,
    } = *context;
    let mut result = String::with_capacity(input.len());
    let mut rest = input;
    let mut substituted = false;

    while let Some(start) = rest.find("{{secret:") {
        result.push_str(&rest[..start]);
        let after_prefix = &rest[start + "{{secret:".len()..];
        let Some(end) = after_prefix.find("}}") else {
            return Err(SecretSubstitutionError::Fatal(
                t!(crate::extensions::strings::SECRET_UNCLOSED_PLACEHOLDER).to_string(),
            ));
        };
        let secret_name = after_prefix[..end].trim();
        let decl = secrets
            .iter()
            .find(|decl| decl.name == secret_name)
            .ok_or_else(|| {
                SecretSubstitutionError::Fatal(
                    t!(
                        crate::extensions::strings::SECRET_UNDECLARED,
                        extension = extension_name,
                        secret = secret_name
                    )
                    .to_string(),
                )
            })?;
        if !host_matches_allowlist(target_host, &decl.hosts, configured_base_host) {
            return Err(SecretSubstitutionError::Fatal(
                t!(
                    crate::extensions::strings::SECRET_HOST_DENIED,
                    secret = secret_name,
                    host = target_host
                )
                .to_string(),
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
) -> Result<String, SecretSubstitutionError> {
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
    Err(SecretSubstitutionError::Missing(
        t!(
            crate::extensions::strings::SECRET_NOT_CONFIGURED,
            secret = decl.name.as_str(),
            extension = extension_name,
            env = env_name.as_str()
        )
        .to_string(),
    ))
}
