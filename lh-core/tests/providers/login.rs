//! The OpenAI subscription login against a local OAuth stub: dynamic
//! registration, state and PKCE, a JWKS-validated ID token, transparent refresh
//! with rotation, revocation, and no leftover callback listener.

use std::{
    net::TcpStream,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use lh_core::{
    bootstrap::{open_auth_database, open_credential_store},
    testing::provider::login::Endpoints,
    testing::provider::{Credential, OpenAiLogin, credentials::CredentialStore},
    testing::store::TimestampMs,
};
use rsa::pkcs8::{EncodePrivateKey, LineEnding};
use rsa::traits::PublicKeyParts;

use super::{
    stub::{StubResponse, StubServer},
    temp_home,
};

struct OAuthKeys {
    jwk: serde_json::Value,
    encoding: EncodingKey,
}

fn generate_keys() -> OAuthKeys {
    let mut rng = rand::thread_rng();
    let private = rsa::RsaPrivateKey::new(&mut rng, 2048).unwrap();
    let public = private.to_public_key();
    let n = URL_SAFE_NO_PAD.encode(public.n().to_bytes_be());
    let e = URL_SAFE_NO_PAD.encode(public.e().to_bytes_be());
    let jwk = serde_json::json!({
        "kty": "RSA", "kid": "test-key", "use": "sig", "alg": "RS256", "n": n, "e": e
    });
    let pem = private.to_pkcs8_pem(LineEnding::LF).unwrap();
    let encoding = EncodingKey::from_rsa_pem(pem.as_bytes()).unwrap();
    OAuthKeys { jwk, encoding }
}

fn query_param(url: &str, key: &str) -> String {
    let query = url.split_once('?').unwrap().1;
    url::form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
        .unwrap()
}

struct Harness {
    login: OpenAiLogin,
    store: CredentialStore,
    nonce: Arc<Mutex<String>>,
    _server: StubServer,
}

fn harness() -> Harness {
    let home = temp_home();
    let store = open_credential_store(open_auth_database(&home));
    let keys = generate_keys();
    let nonce = Arc::new(Mutex::new(String::new()));
    let base = Arc::new(Mutex::new(String::new()));

    let handler_nonce = Arc::clone(&nonce);
    let handler_base = Arc::clone(&base);
    let server = StubServer::start(move |request| {
        let base = handler_base.lock().unwrap().clone();
        let path = request.path.split('?').next().unwrap_or("");
        match path {
            "/.well-known/openid-configuration" => StubResponse::json(
                serde_json::json!({
                    "issuer": base,
                    "jwks_uri": format!("{base}/jwks"),
                    "revocation_endpoint": format!("{base}/revoke"),
                })
                .to_string(),
            ),
            "/jwks" => StubResponse::json(serde_json::json!({ "keys": [keys.jwk] }).to_string()),
            "/token" => {
                let nonce = handler_nonce.lock().unwrap().clone();
                let refresh = request.body.contains("grant_type=refresh_token");
                let mut header = Header::new(Algorithm::RS256);
                header.kid = Some("test-key".to_owned());
                let claims = serde_json::json!({
                    "sub": "user-1",
                    "iss": base,
                    "aud": "oaiapp_test",
                    "exp": 9_999_999_999_i64,
                    "nonce": nonce,
                    "email": "user@example.com",
                });
                let id_token = jsonwebtoken::encode(&header, &claims, &keys.encoding).unwrap();
                StubResponse::json(serde_json::json!({
                    "access_token": if refresh { "access-2" } else { "access-1" },
                    "refresh_token": if refresh { "refresh-2" } else { "refresh-1" },
                    "id_token": id_token,
                    "expires_in": 3600,
                    "scope": "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct",
                }).to_string())
            }
            "/revoke" => StubResponse::status(200, ""),
            _ => StubResponse::status(404, "{}"),
        }
    });
    *base.lock().unwrap() = server.base_url();

    let endpoints = Endpoints {
        authorize: format!("{}/authorize", server.base_url()),
        token: format!("{}/token", server.base_url()),
        well_known: format!("{}/.well-known/openid-configuration", server.base_url()),
        issuer: server.base_url(),
        resource: server.base_url(),
    };
    let login = OpenAiLogin::new(
        endpoints,
        lh_core::testing::provider::http::HttpClient::new(),
        store.clone(),
    );
    Harness {
        login,
        store,
        nonce,
        _server: server,
    }
}

fn send_callback(redirect_uri: &str, state: &str) -> thread::JoinHandle<()> {
    let url = format!("{redirect_uri}?code=test-code&state={state}&client_id=oaiapp_test");
    thread::spawn(move || {
        let parsed = url::Url::parse(&url).unwrap();
        let host = parsed.host_str().unwrap();
        let port = parsed.port().unwrap();
        let path = format!("{}?{}", parsed.path(), parsed.query().unwrap());
        let mut stream = TcpStream::connect((host, port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        use std::io::Write;
        let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = String::new();
        use std::io::Read;
        let _ = stream.read_to_string(&mut response);
    })
}

#[tokio::test]
async fn login_registers_validates_and_stores_then_leaves_no_listener() {
    let harness = harness();
    let attempt = harness.login.begin(None).await.unwrap();
    assert!(
        attempt
            .authorize_url
            .contains("client_id=dynamic_agent_client")
    );
    assert!(attempt.authorize_url.contains("code_challenge_method=S256"));
    assert!(
        attempt
            .authorize_url
            .contains("ext_agent_host_id=urn%3Auuid%3A")
    );

    let state = query_param(&attempt.authorize_url, "state");
    let nonce = query_param(&attempt.authorize_url, "nonce");
    let redirect_uri = query_param(&attempt.authorize_url, "redirect_uri");
    *harness.nonce.lock().unwrap() = nonce;
    let port: u16 = url::Url::parse(&redirect_uri).unwrap().port().unwrap();

    let browser = send_callback(&redirect_uri, &state);
    let tokens = harness
        .login
        .complete(attempt, "openai-login", TimestampMs(1_000))
        .await
        .unwrap();
    browser.join().unwrap();

    assert_eq!(tokens.access_token.expose(), "access-1");
    assert_eq!(tokens.client_id, "oaiapp_test");
    assert!(
        tokens
            .scopes
            .iter()
            .any(|s| s == "chatgpt.tokens.use.direct")
    );
    let stored = harness
        .store
        .get("openai-login", "openai-subscription")
        .await
        .unwrap();
    assert!(matches!(stored, Some(Credential::Login(_))));

    thread::sleep(Duration::from_millis(50));
    assert!(
        TcpStream::connect(("127.0.0.1", port)).is_err(),
        "the callback listener must be gone"
    );
}

#[tokio::test]
async fn a_state_mismatch_is_rejected() {
    let harness = harness();
    let attempt = harness.login.begin(None).await.unwrap();
    let redirect_uri = query_param(&attempt.authorize_url, "redirect_uri");
    *harness.nonce.lock().unwrap() = query_param(&attempt.authorize_url, "nonce");
    let browser = send_callback(&redirect_uri, "wrong-state");
    let result = harness
        .login
        .complete(attempt, "openai-login", TimestampMs(1_000))
        .await;
    browser.join().unwrap();
    assert!(result.is_err());
}

#[tokio::test]
async fn refresh_rotates_the_refresh_token() {
    let harness = harness();
    let attempt = harness.login.begin(None).await.unwrap();
    let state = query_param(&attempt.authorize_url, "state");
    let redirect_uri = query_param(&attempt.authorize_url, "redirect_uri");
    *harness.nonce.lock().unwrap() = query_param(&attempt.authorize_url, "nonce");
    let browser = send_callback(&redirect_uri, &state);
    let tokens = harness
        .login
        .complete(attempt, "openai-login", TimestampMs(1_000))
        .await
        .unwrap();
    browser.join().unwrap();

    let refreshed = harness
        .login
        .refresh("openai-login", &tokens, TimestampMs(2_000))
        .await
        .unwrap();
    assert_eq!(refreshed.access_token.expose(), "access-2");
    assert_eq!(refreshed.refresh_token.expose(), "refresh-2");
}

#[tokio::test]
async fn revocation_clears_the_credential() {
    let harness = harness();
    let attempt = harness.login.begin(None).await.unwrap();
    let state = query_param(&attempt.authorize_url, "state");
    let redirect_uri = query_param(&attempt.authorize_url, "redirect_uri");
    *harness.nonce.lock().unwrap() = query_param(&attempt.authorize_url, "nonce");
    let browser = send_callback(&redirect_uri, &state);
    let tokens = harness
        .login
        .complete(attempt, "openai-login", TimestampMs(1_000))
        .await
        .unwrap();
    browser.join().unwrap();

    harness.login.revoke("openai-login", &tokens).await.unwrap();
    assert!(
        harness
            .store
            .get("openai-login", "openai-subscription")
            .await
            .unwrap()
            .is_none()
    );
}
