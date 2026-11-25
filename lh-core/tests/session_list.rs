#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::{
    ModelResponse, NullEventSink, Provider, ToolRegistry, bootstrap,
    testing::project_state::ensure_state_tree,
    testing::provider::{ModelRequest, ProviderError},
    testing::session::turn_loop::SessionCapabilities,
    testing::store::{SessionId, TimestampMs},
    testing::tools::{FailClosedReviewer, UnavailableAnswerer},
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("lh-list-{}-{time}-{serial}", std::process::id()));
        fs::create_dir(&root).unwrap();
        ensure_state_tree(&root).unwrap();
        Self { root }
    }

    async fn session(&self, id: &str, message: &str, now: i64) {
        let provider = StubProvider;
        let runner = bootstrap::open_runner(
            &self.root,
            bootstrap::open_project_database(&self.root),
            &SessionId::new(id).unwrap(),
            SessionCapabilities {
                provider: Arc::new(provider),
                reviewer: Arc::new(FailClosedReviewer),
                answerer: Arc::new(UnavailableAnswerer),
                asker: Arc::new(lh_core::UnavailableAsker),
                tools: ToolRegistry::new(),
                extensions: None,
                events: Arc::new(NullEventSink),
                model: "stub".to_owned(),
                thinking: 0.0,
                configuration: lh_core::SharedConfiguration::new(lh_core::Configuration::default()),
                catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&std::env::temp_dir().join("lh-absent-catalog"))),
                apply_provider: None,
                apply_model: None,
                provider_factory: None,
            },
            TimestampMs(now),
        )
        .await
        .unwrap();
        runner.submit(message, TimestampMs(now + 1)).await.unwrap();
        let mut tick = now + 2;
        runner
            .run_turns(&mut || {
                tick += 1;
                TimestampMs(tick)
            })
            .await
            .unwrap();
        runner.end_session().await;
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct StubProvider;

#[async_trait::async_trait]
impl Provider for StubProvider {
    async fn complete(&self, _request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        Ok(ModelResponse {
            text: Some("reply".to_owned()),
            tool_calls: Vec::new(),
            usage: None,
            ..Default::default()
        })
    }
}

#[tokio::test]
async fn listing_returns_metadata_and_previews_newest_first() {
    let fixture = Fixture::new();
    fixture.session("older", "first question", 100).await;
    fixture.session("newer", "second question", 500).await;

    let listings = bootstrap::list_sessions(&fixture.root).await;
    assert_eq!(listings.len(), 2);
    assert_eq!(listings[0].id.as_str(), "newer");
    assert_eq!(listings[1].id.as_str(), "older");
    assert_eq!(
        listings[0].first_message.as_deref(),
        Some("second question")
    );
    assert!(listings[0].title.is_some());
    assert!(listings[0].updated_at.0 >= listings[1].updated_at.0);
}

#[tokio::test]
async fn listing_skips_foreign_files_and_creates_nothing() {
    let fixture = Fixture::new();
    fixture.session("real", "a question", 100).await;
    let sessions = fixture.root.join(".agents/sessions");
    fs::write(sessions.join("not-a-session.db"), b"junk").unwrap();
    fs::write(sessions.join("notes.txt"), b"ignore me").unwrap();
    let before = fs::read_dir(&sessions).unwrap().count();

    let listings = bootstrap::list_sessions(&fixture.root).await;
    assert_eq!(listings.len(), 1);
    assert_eq!(listings[0].id.as_str(), "real");
    assert_eq!(fs::read_dir(&sessions).unwrap().count(), before);
}

#[tokio::test]
async fn listing_an_absent_directory_is_empty() {
    let fixture = Fixture::new();
    let listings = bootstrap::list_sessions(&fixture.root).await;
    assert!(listings.is_empty());
}
