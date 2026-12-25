use super::types::{Credential, Secret};
use crate::provider::declaration::AuthEntry;

pub(crate) fn api_key_env_var(provider_id: &str) -> String {
    format!(
        "LH_API_KEY_{}",
        provider_id.to_uppercase().replace('-', "_")
    )
}

pub fn resolve_credential(
    auth: &AuthEntry,
    stored: Option<Credential>,
    env_api_key: Option<String>,
) -> Option<Credential> {
    match auth {
        AuthEntry::None => Some(Credential::None),
        AuthEntry::ApiKey { .. } => match stored {
            Some(Credential::ApiKey { api_key }) => Some(Credential::ApiKey { api_key }),
            _ => env_api_key.map(|key| Credential::ApiKey {
                api_key: Secret::new(key),
            }),
        },
        AuthEntry::Login { .. } => match stored {
            Some(credential @ Credential::Login(_)) => Some(credential),
            _ => None,
        },
    }
}
