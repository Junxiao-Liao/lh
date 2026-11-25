//! Credentials store once per provider and auth method at 0600, never leak into
//! Debug output, and resolve store-first with an environment fallback.

use lh_core::{
    bootstrap::{open_auth_database, open_credential_store},
    testing::provider::{
        AuthEntry, Credential, LoginTokens, Secret,
        credentials::{api_key_env_var, resolve_credential},
    },
    testing::store::TimestampMs,
};

use super::temp_home;

fn login_tokens() -> LoginTokens {
    LoginTokens {
        access_token: Secret::new("access-secret"),
        refresh_token: Secret::new("refresh-secret"),
        id_token: "id-token".to_owned(),
        client_id: "oaiapp_1".to_owned(),
        expires_at_ms: TimestampMs(10_000),
        scopes: vec!["chatgpt.tokens.use.direct".to_owned()],
    }
}

#[tokio::test]
async fn an_api_key_round_trips_and_the_file_is_owner_only() {
    let home = temp_home();
    let store = open_credential_store(open_auth_database(&home));
    let credential = Credential::ApiKey {
        api_key: Secret::new("sk-secret"),
    };
    store
        .put("openrouter", "api-key", &credential, TimestampMs(1))
        .await
        .unwrap();
    let got = store.get("openrouter", "api-key").await.unwrap().unwrap();
    assert_eq!(got, credential);
    assert!(!format!("{got:?}").contains("sk-secret"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = home.join(".local/share/lh/auth.db");
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}

#[tokio::test]
async fn a_login_round_trips_and_rotates() {
    let home = temp_home();
    let store = open_credential_store(open_auth_database(&home));
    store
        .put(
            "openai-login",
            "openai-subscription",
            &Credential::Login(login_tokens()),
            TimestampMs(1),
        )
        .await
        .unwrap();
    let got = store
        .get("openai-login", "openai-subscription")
        .await
        .unwrap()
        .unwrap();
    match got {
        Credential::Login(tokens) => {
            assert_eq!(tokens.access_token.expose(), "access-secret");
            assert_eq!(tokens.client_id, "oaiapp_1");
            assert!(!format!("{tokens:?}").contains("refresh-secret"));
        }
        _ => panic!("expected a login credential"),
    }

    let mut rotated = login_tokens();
    rotated.refresh_token = Secret::new("rotated");
    store
        .put(
            "openai-login",
            "openai-subscription",
            &Credential::Login(rotated),
            TimestampMs(2),
        )
        .await
        .unwrap();
    let got = store
        .get("openai-login", "openai-subscription")
        .await
        .unwrap()
        .unwrap();
    match got {
        Credential::Login(tokens) => assert_eq!(tokens.refresh_token.expose(), "rotated"),
        _ => panic!("expected a login credential"),
    }
}

#[tokio::test]
async fn deleting_a_credential_removes_it() {
    let home = temp_home();
    let store = open_credential_store(open_auth_database(&home));
    store
        .put(
            "openrouter",
            "api-key",
            &Credential::ApiKey {
                api_key: Secret::new("sk"),
            },
            TimestampMs(1),
        )
        .await
        .unwrap();
    store.delete("openrouter", "api-key").await.unwrap();
    assert!(store.get("openrouter", "api-key").await.unwrap().is_none());
}

#[test]
fn a_stored_key_wins_and_env_only_fills_a_gap() {
    let stored = Credential::ApiKey {
        api_key: Secret::new("stored"),
    };
    let resolved =
        resolve_credential(&AuthEntry::api_key(), Some(stored), Some("env".to_owned())).unwrap();
    match resolved {
        Credential::ApiKey { api_key } => assert_eq!(api_key.expose(), "stored"),
        _ => panic!("expected an api key"),
    }
    let resolved = resolve_credential(&AuthEntry::api_key(), None, Some("env".to_owned())).unwrap();
    match resolved {
        Credential::ApiKey { api_key } => assert_eq!(api_key.expose(), "env"),
        _ => panic!("expected an api key"),
    }
    assert!(resolve_credential(&AuthEntry::api_key(), None, None).is_none());
    assert_eq!(api_key_env_var("openai-key"), "LH_API_KEY_OPENAI_KEY");
}

#[test]
fn a_login_never_comes_from_the_environment() {
    let auth = AuthEntry::Login {
        flow: "openai-subscription".to_owned(),
    };
    assert!(resolve_credential(&auth, None, Some("env".to_owned())).is_none());
    assert!(resolve_credential(&auth, Some(Credential::Login(login_tokens())), None).is_some());
}
