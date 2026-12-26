use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

use lh_core::{
    api::{
        extensions::FailClosedTrust,
        models::{
            Credential, Endpoints, LoginRegistry, LoginTokens, ModelMessage, ModelReference,
            ModelRequest, ModelResponse, OpenAiLogin, ProviderError, ProviderErrorKind,
            ProviderFactory, Secret,
        },
        storage::TimestampMs,
    },
    bootstrap::{WorkspaceRuntime, WorkspaceRuntimeConfig},
};
use lh_e2e::fixtures::{
    MockWebBackendServer, TestFixture, WebReply, WebRequest, isolated_env_pairs,
    isolated_env_removals,
};
use serde_json::json;

const SIGNED_IN_PROVIDER: &str = "name = \"signed\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n\n[provider]\nid = \"signed\"\nbase_url = \"BASE_URL\"\nformat = \"chat-completions\"\n[provider.auth]\nkind = \"login\"\nflow = \"openai-subscription\"\n[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\n";

fn now() -> TimestampMs {
    TimestampMs(lh_e2e::fixtures::hours_ago_ms(0))
}

fn server_with_renewal(
    renewal: impl Fn(usize) -> WebReply + Send + Sync + 'static,
) -> MockWebBackendServer {
    let renewals = AtomicUsize::new(0);
    MockWebBackendServer::start(move |request: &WebRequest| {
        if request.path == "/token" {
            return renewal(renewals.fetch_add(1, Ordering::SeqCst));
        }
        let used = request.header("authorization").unwrap_or_default();
        WebReply::json(
            200,
            &json!({ "choices": [{ "message": { "content": used }, "finish_reason": "stop" }] }),
        )
    })
}

fn renewed() -> WebReply {
    WebReply::json(
        200,
        &json!({
            "access_token": "renewed", "refresh_token": "next", "id_token": "id",
            "expires_in": 3600, "scope": "",
        }),
    )
}

async fn ask(
    tag: &str,
    server: &MockWebBackendServer,
    expires_at_ms: i64,
) -> Result<ModelResponse, ProviderError> {
    let fixture = TestFixture::new(tag);
    let isolated = isolated_env_removals()
        .into_iter()
        .map(|key| (key, None))
        .chain(
            isolated_env_pairs(&fixture.home)
                .into_iter()
                .map(|(key, value)| (key.to_owned(), Some(value))),
        )
        .collect::<Vec<_>>();
    Box::pin(temp_env::async_with_vars(
        isolated,
        ask_in(&fixture, server, expires_at_ms),
    ))
    .await
}

async fn ask_in(
    fixture: &TestFixture,
    server: &MockWebBackendServer,
    expires_at_ms: i64,
) -> Result<ModelResponse, ProviderError> {
    fixture.suppress_official_extensions();
    let manifest = SIGNED_IN_PROVIDER.replace("BASE_URL", &server.base_url());
    let source = fixture.write_extension("signed-ext", &manifest, "return {}\n");
    fixture.install_extension(&source, None);
    let runtime = WorkspaceRuntime::open(WorkspaceRuntimeConfig {
        workspace_root: fixture.root.clone(),
        home: fixture.home.clone(),
        explicit_extensions: &[],
        frontend_keys: Vec::new(),
        trust: &FailClosedTrust,
        interrupt: Arc::new(AtomicBool::new(false)),
        now: now(),
    })
    .await
    .unwrap();
    runtime
        .credentials()
        .put(
            "signed",
            "openai-subscription",
            &Credential::Login(LoginTokens {
                access_token: Secret::new("saved"),
                refresh_token: Secret::new("refresh"),
                id_token: "id".to_owned(),
                client_id: "client".to_owned(),
                expires_at_ms: TimestampMs(expires_at_ms),
                scopes: Vec::new(),
            }),
            now(),
        )
        .await
        .unwrap();
    let login = OpenAiLogin::new(
        Endpoints {
            token: format!("{}/token", server.base_url()),
            ..Endpoints::default()
        },
        runtime.http().clone(),
        runtime.credentials().clone(),
    );
    let provider = ProviderFactory::new(
        runtime.providers().clone(),
        runtime.credentials().clone(),
        runtime.catalog_fetcher().clone(),
        LoginRegistry::with_openai(login),
        runtime.http().clone(),
    )
    .resolve(&ModelReference::parse("signed/m1").unwrap())?
    .provider;
    let request = ModelRequest {
        model: "m1".to_owned(),
        messages: vec![ModelMessage::User {
            text: "question".to_owned(),
        }],
        ..Default::default()
    };
    let (events, _) = tokio::sync::mpsc::unbounded_channel();
    provider
        .complete_stream(&request, events, Default::default())
        .await
}

#[tokio::test(flavor = "multi_thread")]
async fn renewing_the_sign_in_waits_for_the_service_to_come_back() {
    let server = server_with_renewal(|attempt| match attempt {
        0 => WebReply::json(503, &json!({ "error": "unavailable" })),
        _ => renewed(),
    });
    let answer = Box::pin(ask("renewal-outage", &server, now().0 - 1))
        .await
        .unwrap();
    assert_eq!(answer.text.as_deref(), Some("Bearer renewed"));
    assert_eq!(server.requests_to("POST", "/token").len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_that_is_still_valid_is_used_when_it_cannot_be_renewed() {
    let server = server_with_renewal(|_| WebReply::json(503, &json!({ "error": "unavailable" })));
    let answer = Box::pin(ask("renewal-later", &server, now().0 + 50_000))
        .await
        .unwrap();
    assert_eq!(answer.text.as_deref(), Some("Bearer saved"));
    assert_eq!(server.requests_to("POST", "/token").len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_that_is_gone_asks_to_sign_in_again() {
    let server = server_with_renewal(|_| WebReply::json(400, &json!({ "error": "invalid_grant" })));
    let error = Box::pin(ask("renewal-gone", &server, now().0 - 1))
        .await
        .unwrap_err();
    assert_eq!(error.kind, ProviderErrorKind::RefreshFailed);
    assert_eq!(server.requests_to("POST", "/token").len(), 1);
}
