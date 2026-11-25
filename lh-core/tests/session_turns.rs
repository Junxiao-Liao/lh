#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::VecDeque,
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use lh_core::NullEventSink;
use lh_core::{
    bootstrap,
    testing::entry_tree::{EntryKind, EntryTree, payload_text},
    testing::input_admission::{AdmissionSeq, DurableInput, InputAdmission, InputState},
    testing::project_state::ensure_state_tree,
    testing::provider::{ModelMessage, ModelRequest, ModelResponse, Provider, ProviderError},
    testing::session::{
        Session,
        turn_loop::{
            ContextReason, LiveContexts, SessionCapabilities, SessionRunner, TurnLoopError,
        },
    },
    testing::store::{SessionId, TimestampMs},
    testing::tools::{FailClosedReviewer, ToolRegistry, UnavailableAnswerer},
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    root: PathBuf,
    sessions: PathBuf,
    id: SessionId,
}

struct Stores {
    session: Session,
    entries: EntryTree,
    inputs: InputAdmission,
    contexts: LiveContexts,
}

impl Fixture {
    fn new() -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("lh-turns-{}-{time}-{serial}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let agents = ensure_state_tree(&root).unwrap();
        Self {
            root,
            sessions: agents.join("sessions"),
            id: SessionId::new("turns").unwrap(),
        }
    }

    async fn stores(&self) -> Stores {
        let database = bootstrap::open_session(&self.sessions, &self.id, TimestampMs(0))
            .await
            .unwrap();
        Stores {
            session: Session::new(&database),
            entries: EntryTree::new(&database),
            inputs: InputAdmission::new(&database),
            contexts: LiveContexts::new(&database),
        }
    }

    fn db(&self) -> PathBuf {
        self.sessions.join(format!("{}.db", self.id.as_str()))
    }

    async fn raw(&self) -> turso::Connection {
        turso::Builder::new_local(self.db().to_str().unwrap())
            .build()
            .await
            .unwrap()
            .connect()
            .unwrap()
    }

    async fn runner(&self, provider: StubProvider) -> SessionRunner {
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
                model: "stub".to_owned(),
                thinking: 0.0,
                configuration: lh_core::SharedConfiguration::new(lh_core::Configuration::default()),
                catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&std::env::temp_dir().join("lh-absent-catalog"))),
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

enum Step {
    Respond(String),
    Fail(String),
    Gated {
        notify: mpsc::Sender<()>,
        release: mpsc::Receiver<()>,
        respond: String,
    },
}

struct StubState {
    script: VecDeque<Step>,
    requests: Vec<ModelRequest>,
}

#[derive(Clone)]
struct StubProvider {
    state: Arc<Mutex<StubState>>,
}

impl StubProvider {
    fn scripted(steps: Vec<Step>) -> Self {
        Self {
            state: Arc::new(Mutex::new(StubState {
                script: steps.into(),
                requests: Vec::new(),
            })),
        }
    }

    fn requests(&self) -> Vec<ModelRequest> {
        self.state.lock().unwrap().requests.clone()
    }
}

#[async_trait::async_trait]
impl Provider for StubProvider {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        let step = {
            let mut state = self.state.lock().unwrap();
            state.requests.push(request.clone());
            state.script.pop_front()
        };
        match step {
            Some(Step::Respond(text)) => Ok(ModelResponse {
                text: Some(text),
                tool_calls: Vec::new(),
                usage: None,
                ..Default::default()
            }),
            Some(Step::Fail(message)) => Err(ProviderError::new(message)),
            Some(Step::Gated {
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
            None => Err(ProviderError::new("script exhausted")),
        }
    }
}

fn user(text: &str) -> ModelMessage {
    ModelMessage::User {
        text: text.to_owned(),
    }
}

fn assistant(text: &str) -> ModelMessage {
    ModelMessage::Assistant {
        text: text.to_owned(),
    }
}

#[tokio::test]
async fn one_turn_records_context_title_and_boundary() {
    let fixture = Fixture::new();
    let stub = StubProvider::scripted(vec![
        Step::Respond("first reply".into()),
        Step::Respond("second reply".into()),
    ]);
    let runner = fixture.runner(stub.clone()).await;
    runner.submit("hello there", TimestampMs(10)).await.unwrap();
    let completed = runner.run_turns(&mut clock(20)).await.unwrap();
    assert_eq!(completed.len(), 1);
    let turn = &completed[0];
    assert_eq!(
        payload_text(&turn.user_entries[0].payload).unwrap(),
        "hello there"
    );
    assert_eq!(
        payload_text(&turn.assistant_entry.payload).unwrap(),
        "first reply"
    );
    assert_eq!(turn.boundary_entry.kind, EntryKind::TurnBoundary);
    assert_eq!(stub.requests().len(), 1);
    assert_eq!(stub.requests()[0].messages, vec![user("hello there")]);
    let stores = fixture.stores().await;
    let metadata = stores.session.metadata().await.unwrap();
    assert_eq!(metadata.title.as_deref(), Some("hello there"));
    assert_eq!(
        stores.entries.active_leaf().await.unwrap(),
        Some(turn.boundary_entry.ordinal)
    );
    let input = stores.inputs.input(AdmissionSeq(1)).await.unwrap().unwrap();
    assert_eq!(
        input.state,
        InputState::Delivered {
            entry: turn.user_entries[0].ordinal,
            at: TimestampMs(21)
        }
    );
    assert!(
        stores
            .inputs
            .pending_inputs_after(None, 10.try_into().unwrap())
            .await
            .unwrap()
            .is_empty()
    );
    let context = stores.contexts.open_live_context().await.unwrap().unwrap();
    assert_eq!(context.reason, ContextReason::Creation);
    assert_eq!(context.start_entry, turn.user_entries[0].ordinal);
    drop(runner);

    let runner = fixture.runner(stub).await;
    runner.submit("more", TimestampMs(30)).await.unwrap();
    let completed = runner.run_turns(&mut clock(40)).await.unwrap();
    assert_eq!(completed.len(), 1);
    let reopened_context = fixture
        .stores()
        .await
        .contexts
        .open_live_context()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reopened_context.sequence, context.sequence);
}

#[tokio::test]
async fn pending_inputs_promote_to_own_messages_in_one_turn() {
    let fixture = Fixture::new();
    let stub = StubProvider::scripted(vec![Step::Respond("reply".into())]);
    let runner = fixture.runner(stub.clone()).await;
    for text in ["one", "two", "three"] {
        runner.submit(text, TimestampMs(10)).await.unwrap();
    }
    let completed = runner.run_turns(&mut clock(20)).await.unwrap();
    assert_eq!(completed.len(), 1);
    let turn = &completed[0];
    let texts: Vec<_> = turn
        .user_entries
        .iter()
        .map(|entry| payload_text(&entry.payload).unwrap())
        .collect();
    assert_eq!(texts, ["one", "two", "three"]);
    for (index, entry) in turn.user_entries.iter().enumerate() {
        let input = store_input(&fixture, index as i64 + 1).await;
        assert_eq!(
            input.state,
            InputState::Delivered {
                entry: entry.ordinal,
                at: TimestampMs(21)
            }
        );
    }
    let requests = stub.requests();
    assert_eq!(
        requests[0].messages,
        vec![user("one"), user("two"), user("three")]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mid_turn_input_rides_the_next_turn_as_its_own_message() {
    let fixture = Fixture::new();
    let (called, called_rx) = mpsc::channel();
    let (release, release_rx) = mpsc::channel();
    let stub = StubProvider::scripted(vec![
        Step::Gated {
            notify: called,
            release: release_rx,
            respond: "first reply".into(),
        },
        Step::Respond("second reply".into()),
    ]);
    let runner = fixture.runner(stub.clone()).await;
    runner.submit("first", TimestampMs(10)).await.unwrap();
    let submitter = runner.submit_handle();
    let handle = std::thread::spawn(move || {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async move {
            let mut clock = clock(20);
            runner.run_turns(&mut clock).await
        })
    });
    called_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("provider call started");
    submitter.submit("second", TimestampMs(30)).await.unwrap();
    submitter.submit("third", TimestampMs(31)).await.unwrap();
    drop(submitter);
    release.send(()).unwrap();
    let completed = handle.join().unwrap().unwrap();
    assert_eq!(completed.len(), 2);
    let requests = stub.requests();
    let follow_up = &completed[1];
    let texts: Vec<_> = follow_up
        .user_entries
        .iter()
        .map(|entry| payload_text(&entry.payload).unwrap())
        .collect();
    assert_eq!(texts, ["second", "third"]);
    assert_eq!(
        payload_text(&follow_up.assistant_entry.payload).unwrap(),
        "second reply"
    );
    assert_eq!(
        requests[1].messages,
        vec![
            user("first"),
            assistant("first reply"),
            user("second"),
            user("third"),
        ]
    );
}

#[tokio::test]
async fn provider_failure_leaves_an_incomplete_turn_without_losing_input() {
    let fixture = Fixture::new();
    let stub = StubProvider::scripted(vec![
        Step::Fail("network down".into()),
        Step::Respond("later reply".into()),
    ]);
    let runner = fixture.runner(stub.clone()).await;
    runner.submit("first", TimestampMs(10)).await.unwrap();
    let error = runner.run_turns(&mut clock(20)).await.unwrap_err();
    assert!(
        matches!(error, TurnLoopError::Provider(ref failure) if failure.message == "network down")
    );
    let stores = fixture.stores().await;
    let entries = stores
        .entries
        .entries_after(None, 10.try_into().unwrap())
        .await
        .unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].kind, EntryKind::UserMessage);
    assert!(
        stores
            .inputs
            .pending_inputs_after(None, 10.try_into().unwrap())
            .await
            .unwrap()
            .is_empty()
    );
    drop(stores);

    runner.submit("follow-up", TimestampMs(40)).await.unwrap();
    let completed = runner.run_turns(&mut clock(50)).await.unwrap();
    assert_eq!(completed.len(), 1);
    let requests = stub.requests();
    assert_eq!(requests[1].messages, vec![user("first"), user("follow-up")]);
}

#[tokio::test]
async fn request_follows_the_active_branch_not_ordinal_order() {
    let fixture = Fixture::new();
    let stub = StubProvider::scripted(vec![
        Step::Respond("first reply".into()),
        Step::Respond("branch reply".into()),
    ]);
    let runner = fixture.runner(stub.clone()).await;
    runner.submit("root", TimestampMs(10)).await.unwrap();
    let first = runner.run_turns(&mut clock(20)).await.unwrap();
    let user_root = first[0].user_entries[0].ordinal;
    let stores = fixture.stores().await;
    stores
        .entries
        .set_active_leaf(Some(user_root), TimestampMs(30))
        .await
        .unwrap();
    drop(stores);
    runner.submit("branch", TimestampMs(40)).await.unwrap();
    let completed = runner.run_turns(&mut clock(50)).await.unwrap();
    assert_eq!(completed.len(), 1);
    let requests = stub.requests();
    assert_eq!(requests[1].messages, vec![user("root"), user("branch")]);
}

#[tokio::test]
async fn claim_rolls_back_every_entry_and_delivery_on_failure() {
    let fixture = Fixture::new();
    let stub = StubProvider::scripted(vec![Step::Respond("reply".into())]);
    let runner = fixture.runner(stub).await;
    runner.submit("one", TimestampMs(10)).await.unwrap();
    runner.submit("two", TimestampMs(11)).await.unwrap();
    let raw = fixture.raw().await;
    raw.execute(
        "CREATE TRIGGER reject_second_entry BEFORE INSERT ON message_entry
         WHEN (SELECT COUNT(*) FROM message_entry) >= 1
         BEGIN SELECT RAISE(ABORT, 'injected failure'); END",
        (),
    )
    .await
    .unwrap();
    drop(raw);
    assert!(runner.run_turns(&mut clock(20)).await.is_err());
    let stores = fixture.stores().await;
    assert!(
        stores
            .entries
            .entries_after(None, 10.try_into().unwrap())
            .await
            .unwrap()
            .is_empty()
    );
    let pending: Vec<_> = stores
        .inputs
        .pending_inputs_after(None, 10.try_into().unwrap())
        .await
        .unwrap()
        .into_iter()
        .map(|input| input.payload)
        .collect();
    assert_eq!(pending.len(), 2);
    drop(stores);
    let raw = fixture.raw().await;
    raw.execute("DROP TRIGGER reject_second_entry", ())
        .await
        .unwrap();
    drop(raw);
}

#[tokio::test]
async fn empty_input_is_refused_without_admission() {
    let fixture = Fixture::new();
    let runner = fixture.runner(StubProvider::scripted(Vec::new())).await;
    assert!(matches!(
        runner.submit("", TimestampMs(10)).await,
        Err(TurnLoopError::EmptyInput)
    ));
    let stores = fixture.stores().await;
    assert!(
        stores
            .inputs
            .pending_inputs_after(None, 10.try_into().unwrap())
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn second_runner_in_the_same_process_is_refused_busy() {
    let fixture = Fixture::new();
    let runner = fixture.runner(StubProvider::scripted(Vec::new())).await;
    let result = bootstrap::open_runner(
        &fixture.root,
        bootstrap::open_project_database(&fixture.root),
        &fixture.id,
        SessionCapabilities {
            provider: Arc::new(StubProvider::scripted(Vec::new())),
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
        TimestampMs(5),
    )
    .await;
    assert!(matches!(result, Err(TurnLoopError::Busy { .. })));
    drop(runner);
    bootstrap::open_runner(
        &fixture.root,
        bootstrap::open_project_database(&fixture.root),
        &fixture.id,
        SessionCapabilities {
            provider: Arc::new(StubProvider::scripted(Vec::new())),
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
        TimestampMs(6),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn an_idle_session_runs_no_worker() {
    let fixture = Fixture::new();
    let stub = StubProvider::scripted(vec![Step::Respond("reply".into())]);
    let runner = fixture.runner(stub.clone()).await;
    runner.submit("hello", TimestampMs(10)).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        stub.requests().is_empty(),
        "admitted input ran without the owner driving the turn"
    );
    let stores = fixture.stores().await;
    assert!(
        stores
            .entries
            .entries_after(None, 10.try_into().unwrap())
            .await
            .unwrap()
            .is_empty(),
        "an idle session wrote entries on its own"
    );
    drop(stores);
    let completed = runner.run_turns(&mut clock(20)).await.unwrap();
    assert_eq!(completed.len(), 1);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        stub.requests().len(),
        1,
        "a completed turn kept running on its own"
    );
}

#[tokio::test]
async fn title_comes_from_the_first_user_message_and_stays() {
    let fixture = Fixture::new();
    let long = "x".repeat(150);
    let stub = StubProvider::scripted(vec![Step::Respond("r1".into()), Step::Respond("r2".into())]);
    let runner = fixture.runner(stub).await;
    runner.submit(&long, TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    runner
        .submit("short second message", TimestampMs(30))
        .await
        .unwrap();
    runner.run_turns(&mut clock(40)).await.unwrap();
    assert_eq!(
        fixture
            .stores()
            .await
            .session
            .metadata()
            .await
            .unwrap()
            .title,
        Some("x".repeat(100))
    );
}

async fn store_input(fixture: &Fixture, sequence: i64) -> DurableInput {
    fixture
        .stores()
        .await
        .inputs
        .input(AdmissionSeq(sequence))
        .await
        .unwrap()
        .unwrap()
}
