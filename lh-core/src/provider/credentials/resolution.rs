use super::types::{Credential, Secret};
use crate::provider::declaration::AuthEntry;

/// The environment variable that supplies an API key when the store has no row:
/// `LH_API_KEY_<PROVIDER_ID_UPPER>`, with hyphens normalized to underscores.
pub fn api_key_env_var(provider_id: &str) -> String {
    format!(
        "LH_API_KEY_{}",
        provider_id.to_uppercase().replace('-', "_")
    )
}

/// Resolves one credential for a declaration. The stored credential wins; an
/// environment API key supplies a secret only when no stored row exists. A
/// subscription login comes only from the store — an environment variable cannot
/// supply login tokens. Project configuration is never a source.
pub fn resolve_credential(
    auth: &AuthEntry,
    stored: Option<Credential>,
    env_api_key: Option<String>,
) -> Option<Credential> {
    match auth {
        AuthEntry::ApiKey => match stored {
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::provider::credentials::types::LoginTokens;
    use crate::store::TimestampMs;

    fn stored_key() -> Credential {
        Credential::ApiKey {
            api_key: Secret::new("stored"),
        }
    }

    fn stored_login() -> Credential {
        Credential::Login(LoginTokens {
            access_token: Secret::new("access"),
            refresh_token: Secret::new("refresh"),
            id_token: String::new(),
            client_id: String::new(),
            expires_at_ms: TimestampMs(0),
            scopes: Vec::new(),
        })
    }

    #[test]
    fn the_env_var_name_is_provider_scoped() {
        assert_eq!(api_key_env_var("openrouter"), "LH_API_KEY_OPENROUTER");
        assert_eq!(api_key_env_var("openai-key"), "LH_API_KEY_OPENAI_KEY");
    }

    #[test]
    fn a_stored_api_key_wins_over_the_environment() {
        let resolved = resolve_credential(
            &AuthEntry::ApiKey,
            Some(stored_key()),
            Some("env".to_owned()),
        )
        .unwrap();
        match resolved {
            Credential::ApiKey { api_key } => assert_eq!(api_key.expose(), "stored"),
            _ => panic!("expected an api key"),
        }
    }

    #[test]
    fn the_environment_supplies_a_key_only_without_a_stored_row() {
        let resolved =
            resolve_credential(&AuthEntry::ApiKey, None, Some("env".to_owned())).unwrap();
        match resolved {
            Credential::ApiKey { api_key } => assert_eq!(api_key.expose(), "env"),
            _ => panic!("expected an api key"),
        }
        assert!(resolve_credential(&AuthEntry::ApiKey, None, None).is_none());
    }

    #[test]
    fn a_login_comes_only_from_the_store() {
        assert!(resolve_credential(&AuthEntry::login_flow(), Some(stored_login()), None).is_some());
        assert!(
            resolve_credential(&AuthEntry::login_flow(), None, Some("env".to_owned())).is_none()
        );
        assert!(resolve_credential(&AuthEntry::login_flow(), Some(stored_key()), None).is_none());
    }

    impl AuthEntry {
        fn login_flow() -> Self {
            AuthEntry::Login {
                flow: "openai-subscription".to_owned(),
            }
        }
    }
}
