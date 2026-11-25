#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Side requests: a display-only answer mid-turn, no session entries or
//! request changes, auxiliary usage attribution, and cancellation that keeps
//! the usage spent so far.

use std::{
    collections::VecDeque,
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use lh_core::{
    ModelStreamEvent, NullEventSink, Usage,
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
            std::env::temp_dir().join(format!("lh-side-{}-{time}-{serial}", std::process::id()));
        fs::create_dir(&root).unwrap();
        ensure_state_tree(&root).unwrap();
        Self {
            root,
            id: SessionId::new("side").unwrap(),
        }
    }

    async fn runner(&self, provider: SideStub) -> lh_core::SessionRunner {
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

enum TurnStep {
    Respond(String),
    Gated {
        notify: mpsc::Sender<()>,
        release: mpsc::Receiver<()>,
        respond: String,
    },
}

#[derive(Clone)]
struct SideStub {
    turns: Arc<Mutex<VecDeque<TurnStep>>>,
    side_requests: Arc<Mutex<Vec<ModelRequest>>>,
    cancel_after_usage: Arc<AtomicBool>,
}

impl SideStub {
    fn new(turns: Vec<TurnStep>) -> Self {
        Self {
            turns: Arc::new(Mutex::new(turns.into())),
            side_requests: Arc::new(Mutex::new(Vec::new())),
            cancel_after_usage: Arc::new(AtomicBool::new(false)),
        }
    }
}

#[async_trait::async_trait]
impl Provider for SideStub {
    async fn complete(&self, _request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        let step = self.turns.lock().unwrap().pop_front();
        match step {
            Some(TurnStep::Respond(text)) => Ok(ModelResponse {
                text: Some(text),
                tool_calls: Vec::new(),
                usage: Some(Usage {
                    output: 9,
                    ..Default::default()
                }),
                ..Default::default()
            }),
            Some(TurnStep::Gated {
                notify,
                release,
                respond,
            }) => {
                let _ = notify.send(());
                let _ = release.recv_timeout(Duration::from_secs(30));
                Ok(ModelResponse {
                    text: Some(respond),
                    tool_calls: Vec::new(),
                    usage: None,
                    ..Default::default()
                })
            }
            None => Err(ProviderError::new("turn script exhausted")),
        }
    }

    async fn complete_stream(
        &self,
        request: &ModelRequest,
        events: tokio::sync::mpsc::UnboundedSender<ModelStreamEvent>,
        cancel: Arc<AtomicBool>,
    ) -> Result<ModelResponse, ProviderError> {
        if !request.tools.is_empty() {
            return self.complete(request).await;
        }
        self.side_requests.lock().unwrap().push(request.clone());
        let _ = events.send(ModelStreamEvent::TextDelta("side ".to_owned()));
        let _ = events.send(ModelStreamEvent::Usage(Usage {
            output: 5,
            ..Default::default()
        }));
        if self.cancel_after_usage.load(Ordering::Relaxed) {
            while !cancel.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            return Err(ProviderError::cancelled("stub"));
        }
        let _ = events.send(ModelStreamEvent::TextDelta("answer".to_owned()));
        Ok(ModelResponse {
            text: Some("side answer".to_owned()),
            tool_calls: Vec::new(),
            usage: Some(Usage {
                output: 7,
                ..Default::default()
            }),
            ..Default::default()
        })
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_side_question_answers_mid_turn_without_entries() {
    let fixture = Fixture::new();
    let (notify, gated) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let provider = SideStub::new(vec![TurnStep::Gated {
        notify,
        release: release_rx,
        respond: "main answer".to_owned(),
    }]);
    let runner = Arc::new(fixture.runner(provider.clone()).await);
    runner.submit("main task", TimestampMs(10)).await.unwrap();

    let turn_runner = Arc::clone(&runner);
    let turn = tokio::spawn(async move {
        turn_runner.run_turns(&mut clock(20)).await.unwrap();
    });
    gated.recv_timeout(Duration::from_secs(30)).unwrap();

    let entries_before = runner
        .history_page(None, std::num::NonZeroU16::new(100).unwrap())
        .await
        .unwrap()
        .len();
    let (events, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let answer = runner
        .side_request(
            "what is happening?",
            events,
            Arc::new(AtomicBool::new(false)),
            &mut clock(40),
        )
        .await
        .unwrap();
    assert_eq!(answer.text.as_deref(), Some("side answer"));
    assert!(!answer.cancelled);
    assert_eq!(answer.usage.unwrap().output, 7);
    let mut deltas = String::new();
    while let Ok(event) = receiver.try_recv() {
        if let ModelStreamEvent::TextDelta(text) = event {
            deltas.push_str(&text);
        }
    }
    assert_eq!(deltas, "side answer");

    let entries_after = runner
        .history_page(None, std::num::NonZeroU16::new(100).unwrap())
        .await
        .unwrap()
        .len();
    assert_eq!(entries_before, entries_after);
    let side_request = provider.side_requests.lock().unwrap()[0].clone();
    assert!(side_request.tools.is_empty());
    assert!(
        side_request
            .messages
            .last()
            .is_some_and(|message| matches!(message, lh_core::ModelMessage::User { text } if text.contains("what is happening?")))
    );

    release_tx.send(()).unwrap();
    turn.await.unwrap();
    let totals = runner.usage_totals().await.unwrap();
    assert_eq!(totals.side.requests, 1);
    assert_eq!(totals.side.output, 7);
    assert_eq!(totals.turn.requests, 1);
}

#[tokio::test]
async fn cancel_records_the_usage_spent_so_far() {
    let fixture = Fixture::new();
    let provider = SideStub::new(vec![TurnStep::Respond("main".to_owned())]);
    provider.cancel_after_usage.store(true, Ordering::Relaxed);
    let runner = fixture.runner(provider).await;
    runner.submit("main task", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();

    let (events, _receiver) = tokio::sync::mpsc::unbounded_channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);
    let canceller = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        flag.store(true, Ordering::Relaxed);
    });
    let answer = runner
        .side_request("slow question", events, cancel, &mut clock(40))
        .await
        .unwrap();
    canceller.await.unwrap();
    assert!(answer.cancelled);
    assert!(answer.text.is_none());
    assert_eq!(answer.usage.unwrap().output, 5);
    let totals = runner.usage_totals().await.unwrap();
    assert_eq!(totals.side.requests, 1);
    assert_eq!(totals.side.output, 5);
}

#[tokio::test]
async fn a_side_question_before_any_turn_still_answers() {
    let fixture = Fixture::new();
    let provider = SideStub::new(vec![]);
    let runner = fixture.runner(provider.clone()).await;
    let (events, _receiver) = tokio::sync::mpsc::unbounded_channel();
    let answer = runner
        .side_request(
            "quick aside",
            events,
            Arc::new(AtomicBool::new(false)),
            &mut clock(10),
        )
        .await
        .unwrap();
    assert_eq!(answer.text.as_deref(), Some("side answer"));
    let entries = runner
        .history_page(None, std::num::NonZeroU16::new(100).unwrap())
        .await
        .unwrap();
    assert!(entries.is_empty());
    assert_eq!(provider.side_requests.lock().unwrap().len(), 1);
}