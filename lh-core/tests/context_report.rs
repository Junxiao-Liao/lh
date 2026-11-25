#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The /context view: sections and free space computed locally, the last
//! reported usage as baseline with an estimated trailing change, unknown
//! windows unavailable, and no network request or mutation.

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
    ContextSectionKind, NullEventSink, Usage,
    bootstrap,
    testing::project_state::ensure_state_tree,
    testing::provider::{ModelEntry, ModelRequest, ModelResponse, Provider, ProviderError},
    testing::session::turn_loop::SessionCapabilities,
    testing::store::{SessionId, TimestampMs},
    testing::tools::{FailClosedReviewer, ToolRegistry, UnavailableAnswerer},
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    root: PathBuf,
    sessions: PathBuf,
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
            std::env::temp_dir().join(format!("lh-context-{}-{time}-{serial}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let agents = ensure_state_tree(&root).unwrap();
        Self {
            root,
            sessions: agents.join("sessions"),
            id: SessionId::new("context").unwrap(),
        }
    }

    fn catalog(&self) -> lh_core::CatalogStore {
        bootstrap::open_catalog_store(&bootstrap::open_user_database(&self.root.join("home")))
    }

    async fn with_window(&self, window: u64) {
        self.catalog()
            .write(
                "stub",
                &[ModelEntry {
                    id: "model".to_owned(),
                    display_name: None,
                    context_window: Some(window),
                    output_limit: Some(4096),
                    thinking_levels: Vec::new(),
                    thinking_style: None,
                    input_image: None,
                }],
                "fixture",
                TimestampMs(1),
            )
            .await
            .unwrap();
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
                catalog: self.catalog(),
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
    script: Arc<Mutex<VecDeque<Usage>>>,
    requests: Arc<Mutex<Vec<ModelRequest>>>,
}

impl StubProvider {
    fn new(usages: Vec<Usage>) -> Self {
        Self {
            script: Arc::new(Mutex::new(usages.into())),
            requests: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn request_count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
}

#[async_trait::async_trait]
impl Provider for StubProvider {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        self.requests.lock().unwrap().push(request.clone());
        let usage = self.script.lock().unwrap().pop_front().unwrap_or_default();
        Ok(ModelResponse {
            text: Some("done".to_owned()),
            tool_calls: Vec::new(),
            usage: Some(usage),
            ..Default::default()
        })
    }
}

fn usage() -> Usage {
    Usage {
        uncached_input: 100,
        cache_read: 50,
        cache_write: 10,
        output: 20,
        reasoning: None,
    }
}

#[tokio::test]
async fn the_baseline_wins_and_the_trailing_change_is_estimated() {
    let fixture = Fixture::new();
    fixture.with_window(10_000).await;
    let runner = fixture.runner(StubProvider::new(vec![usage()])).await;
    runner.submit("hello", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();

    let report = runner.context_report().await.unwrap();
    let baseline = report.baseline.expect("a reported baseline");
    assert_eq!(baseline.reported, usage());
    // The assistant answer and boundary landed after the measured request.
    assert!(baseline.trailing_estimate > 0);
    assert_eq!(
        report.total_estimated,
        baseline.reported.total_input() + baseline.reported.output + baseline.trailing_estimate
    );
    assert_eq!(report.window, Some(10_000));
    assert_eq!(
        report.free_space,
        Some(10_000 - report.total_estimated)
    );
}

#[tokio::test]
async fn an_unknown_window_is_unavailable() {
    let fixture = Fixture::new();
    let runner = fixture.runner(StubProvider::new(vec![usage()])).await;
    runner.submit("hello", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();

    let report = runner.context_report().await.unwrap();
    assert!(report.window.is_none());
    assert!(report.free_space.is_none());
    assert!(report.baseline.is_some());
}

#[tokio::test]
async fn absent_sections_are_shown_as_absent() {
    let fixture = Fixture::new();
    let runner = fixture.runner(StubProvider::new(vec![])).await;
    let report = runner.context_report().await.unwrap();
    let section = |kind| {
        report
            .sections
            .iter()
            .find(|section| section.kind == kind)
            .unwrap()
    };
    assert!(!section(ContextSectionKind::Guidance).present);
    assert!(!section(ContextSectionKind::MemoryIndex).present);
    assert!(!section(ContextSectionKind::Plan).present);
    // The built-in tool set rides the first request even without conversation.
    assert!(section(ContextSectionKind::ToolSchemas).present);
    assert!(section(ContextSectionKind::ToolSchemas).estimated_tokens > 0);
    assert!(!section(ContextSectionKind::Conversation).present);
    assert!(report.baseline.is_none());

    runner
        .set_plan(
            vec![lh_core::PlanEntry {
                content: "survey".to_owned(),
                priority: lh_core::PlanEntryPriority::Medium,
                status: lh_core::PlanEntryStatus::Pending,
            }],
            TimestampMs(5),
        )
        .await
        .unwrap();
    let report = runner.context_report().await.unwrap();
    let plan = report
        .sections
        .iter()
        .find(|section| section.kind == ContextSectionKind::Plan)
        .unwrap();
    assert!(plan.present);
    assert!(plan.estimated_tokens > 0);
}

#[tokio::test]
async fn the_view_makes_no_request_and_mutates_nothing() {
    let fixture = Fixture::new();
    let provider = StubProvider::new(vec![usage()]);
    let runner = fixture.runner(provider.clone()).await;
    runner.submit("hello", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();

    let entries_before = runner
        .history_page(None, std::num::NonZeroU16::new(100).unwrap())
        .await
        .unwrap()
        .len();
    let requests_before = provider.request_count();
    let report = runner.context_report().await.unwrap();
    assert!(report.total_estimated > 0);
    assert_eq!(provider.request_count(), requests_before);
    let entries_after = runner
        .history_page(None, std::num::NonZeroU16::new(100).unwrap())
        .await
        .unwrap()
        .len();
    assert_eq!(entries_before, entries_after);

    // A fresh session gains no context bracket from a read-only view.
    let other = Fixture::new();
    let runner = other.runner(StubProvider::new(vec![])).await;
    runner.context_report().await.unwrap();
    let database = bootstrap::open_session(&other.sessions, &other.id, TimestampMs(1))
        .await
        .unwrap();
    let contexts = lh_core::testing::session::turn_loop::LiveContexts::new(&database);
    assert!(contexts.open_live_context().await.unwrap().is_none());
}

#[tokio::test]
async fn a_zero_report_is_still_a_baseline() {
    let fixture = Fixture::new();
    fixture.with_window(10_000).await;
    let runner = fixture.runner(StubProvider::new(vec![Usage::default()])).await;
    runner
        .submit("a longer question that carries some text", TimestampMs(10))
        .await
        .unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    let report = runner.context_report().await.unwrap();
    // A zero report is still a report: the baseline holds with zero tokens.
    assert!(report.baseline.is_some());
    assert!(report.total_estimated > 0);
}