use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use lh_core::{
    api::{
        extensions::FailClosedTrust,
        models::{ModelMessage, ModelReference, ModelRequest, ModelResponse, ProviderError},
        storage::TimestampMs,
    },
    bootstrap::{WorkspaceRuntime, WorkspaceRuntimeConfig},
};
use lh_e2e::fixtures::{
    MockWebBackendServer, TestFixture, WebReply, hours_ago_ms, isolated_env_pairs,
    isolated_env_removals,
};
use serde_json::json;

async fn ask(runtime: &WorkspaceRuntime) -> Result<ModelResponse, ProviderError> {
    let provider = runtime
        .provider_factory()
        .resolve(&ModelReference::parse("mock/m1").unwrap())?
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

async fn two_requests_at_a_rate_limit(fixture: &TestFixture, server: &MockWebBackendServer) {
    let runtime = WorkspaceRuntime::open(WorkspaceRuntimeConfig {
        workspace_root: fixture.root.clone(),
        home: fixture.home.clone(),
        explicit_extensions: &[],
        frontend_keys: Vec::new(),
        trust: &FailClosedTrust,
        interrupt: Arc::new(AtomicBool::new(false)),
        now: TimestampMs(hours_ago_ms(0)),
    })
    .await
    .unwrap();
    let started = Instant::now();
    let later_request = async {
        while server.requests().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        let refused_at = started.elapsed();
        let answer = ask(&runtime).await;
        (answer, started.elapsed() - refused_at)
    };
    let (first, (second, waited)) = tokio::join!(ask(&runtime), later_request);
    assert_eq!(first.unwrap().text.as_deref(), Some("BACK_AGAIN"));
    assert_eq!(second.unwrap().text.as_deref(), Some("BACK_AGAIN"));
    assert!(waited >= Duration::from_millis(1500), "{waited:?}");
    assert_eq!(server.requests().len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_request_waits_for_the_rate_limit_that_the_first_one_met() {
    let served = AtomicUsize::new(0);
    let server = MockWebBackendServer::start(move |_| {
        match served.fetch_add(1, Ordering::SeqCst) {
            0 => WebReply::json(429, &json!({ "error": { "message": "slow down" } }))
                .with_header("retry-after", "2"),
            _ => WebReply::json(
                200,
                &json!({ "choices": [{ "message": { "content": "BACK_AGAIN" }, "finish_reason": "stop" }] }),
            ),
        }
    });
    let fixture = TestFixture::new("shared-cooldown");
    tokio::task::block_in_place(|| fixture.configured_mock_server(&server.base_url()));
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
        two_requests_at_a_rate_limit(&fixture, &server),
    ))
    .await;
}
