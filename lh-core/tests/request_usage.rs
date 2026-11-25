#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Request usage accounting: rows persist per completed request, totals and
//! the average output rate derive from them, missing telemetry stays
//! unavailable, and resume rebuilds the same figures.

use std::{
    collections::VecDeque,
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::{
    NullEventSink, Usage,
    bootstrap,
    testing::project_state::ensure_state_tree,
    testing::provider::{ModelRequest, ModelResponse, Provider, ProviderError},
    testing::session::turn_loop::SessionCapabilities,
    testing::store::{SessionId, TimestampMs},
    testing::tools::{FailClosedReviewer, ToolRegistry, UnavailableAnswerer},
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    root: PathBuf,
    id: SessionId,
}

impl Fixture {
    fn new() -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("lh-usage-{}-{time}-{serial}", std::process::id()));
        fs::create_dir(&root).unwrap();
        ensure_state_tree(&root).unwrap();
        Self {
            root,
            id: SessionId::new("usage").unwrap(),
        }
    }

    async fn runner(&self, provider: StubProvider) -> lh_core::SessionRunner {
        bootstrap::open_runner(
            &self.root,
            bootstrap::open_project_database(&self.root),
            &self.id,
            SessionCapabilities {
                provider: Arc::new(provider),
                reviewer: Arc::new(FailClosedReviewer),
                answerer: Arc::new(UnavailableAnswerer),
                asker: Arc::new(lh_core::UnavailableAsker),
                tools: ToolRegistry::new(),
                extensions: None,
                events: Arc::new(NullEventSink),
                model: "stub/model".to_owned(),
                thinking: 0.0,
                configuration: lh_core::SharedConfiguration::new(lh_core::Configuration::default()),
                catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(
                    &self.root.join("home"),
                )),
                apply_provider: None,
                apply_model: None,
                provider_factory: None,
            },
            TimestampMs(1),
        )
        .await
        .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn clock(start: i64) -> impl FnMut() -> TimestampMs {
    let mut next = start;
    move || {
        next += 1;
        TimestampMs(next)
    }
}

#[derive(Clone)]
struct StubProvider {
    script: Arc<Mutex<VecDeque<Option<Usage>>>>,
}

impl StubProvider {
    fn new(usages: Vec<Option<Usage>>) -> Self {
        Self {
            script: Arc::new(Mutex::new(usages.into())),
        }
    }
}

#[async_trait::async_trait]
impl Provider for StubProvider {
    async fn complete(&self, _request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        let usage = self.script.lock().unwrap().pop_front().unwrap_or(None);
        Ok(ModelResponse {
            text: Some("done".to_owned()),
            tool_calls: Vec::new(),
            usage,
            ..Default::default()
        })
    }
}

fn usage(output: u64) -> Usage {
    Usage {
        uncached_input: 100,
        cache_read: 50,
        cache_write: 10,
        output,
        reasoning: Some(5),
    }
}

#[tokio::test]
async fn totals_and_rate_derive_from_stored_rows() {
    let fixture = Fixture::new();
    let runner = fixture
        .runner(StubProvider::new(vec![Some(usage(20)), Some(usage(30))]))
        .await;
    runner.submit("first", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    runner.submit("second", TimestampMs(40)).await.unwrap();
    runner.run_turns(&mut clock(50)).await.unwrap();

    let totals = runner.usage_totals().await.unwrap();
    assert_eq!(totals.turn.requests, 2);
    assert_eq!(totals.turn.reported, 2);
    assert_eq!(totals.turn.uncached_input, 200);
    assert_eq!(totals.turn.cache_read, 100);
    assert_eq!(totals.turn.cache_write, 20);
    assert_eq!(totals.turn.output, 50);
    assert_eq!(totals.turn.reasoning, Some(10));
    assert_eq!(totals.total_input(), 320);
    let share = totals.cache_share().unwrap();
    assert!((share - 100.0 / 320.0).abs() < 1e-9);
    // Each request spans two clock ticks: one millisecond of generation.
    let rate = totals.output_rate().unwrap();
    assert!((rate - 50.0 / 0.002).abs() < 1e-6);
    assert_eq!(totals.side.requests, 0);
    assert_eq!(totals.summary.requests, 0);
}

#[tokio::test]
async fn missing_telemetry_is_unavailable_not_zero() {
    let fixture = Fixture::new();
    let runner = fixture.runner(StubProvider::new(vec![None])).await;
    runner.submit("hello", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();

    let totals = runner.usage_totals().await.unwrap();
    assert_eq!(totals.turn.requests, 1);
    assert_eq!(totals.turn.reported, 0);
    assert_eq!(totals.total_output(), 0);
    assert!(totals.cache_share().is_none());
    assert!(totals.output_rate().is_none());
}

#[tokio::test]
async fn rate_is_unavailable_before_the_first_request() {
    let fixture = Fixture::new();
    let runner = fixture.runner(StubProvider::new(vec![])).await;
    let totals = runner.usage_totals().await.unwrap();
    assert_eq!(totals.requests(), 0);
    assert!(totals.output_rate().is_none());
    assert!(totals.cache_share().is_none());
}

#[tokio::test]
async fn resume_rebuilds_totals_from_storage() {
    let fixture = Fixture::new();
    let runner = fixture.runner(StubProvider::new(vec![Some(usage(20))])).await;
    runner.submit("hello", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    let before = runner.usage_totals().await.unwrap();
    runner.end_session().await;
    drop(runner);

    let runner = fixture.runner(StubProvider::new(vec![])).await;
    let after = runner.usage_totals().await.unwrap();
    assert_eq!(before, after);
    assert!(after.output_rate().is_some());
}

#[tokio::test]
async fn side_calls_are_attributed_separately() {
    let fixture = Fixture::new();
    let runner = fixture
        .runner(StubProvider::new(vec![Some(usage(20)), Some(usage(20))]))
        .await;
    runner.submit("hello", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();

    let (events, _receiver) = tokio::sync::mpsc::unbounded_channel();
    let answer = runner
        .side_request(
            "what changed?",
            events,
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
            &mut clock(40),
        )
        .await
        .unwrap();
    assert!(!answer.cancelled);
    let totals = runner.usage_totals().await.unwrap();
    assert_eq!(totals.turn.requests, 1);
    assert_eq!(totals.side.requests, 1);
    assert_eq!(totals.side.reported, 1);
    assert_eq!(totals.side.output, 20);
    assert_eq!(totals.turn.output, 20);
    assert_eq!(totals.requests(), 2);
}