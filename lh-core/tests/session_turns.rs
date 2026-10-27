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

use lh_core::{
    project_state::ensure_state_tree,
    provider::{ModelRequest, ModelResponse, Provider, ProviderError, Role},
    session_runner::{RunnerError, SessionRunner, payload_text},
    session_store::{
        AdmissionSeq, ContextReason, EntryKind, InputState, SessionId, SessionStore, TimestampMs,
    },
};
use rusqlite::Connection;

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
            std::env::temp_dir().join(format!("lh-turns-{}-{time}-{serial}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let agents = ensure_state_tree(&root).unwrap();
        Self {
            root,
            sessions: agents.join("sessions"),
            id: SessionId::new("turns").unwrap(),
        }
    }

    fn store(&self) -> SessionStore {
        SessionStore::open(&self.sessions, &self.id, TimestampMs(0)).unwrap()
    }

    fn db(&self) -> PathBuf {
        self.sessions.join(format!("{}.db", self.id.as_str()))
    }

    fn runner(&self, provider: StubProvider) -> SessionRunner {
        SessionRunner::open(&self.sessions, &self.id, Box::new(provider), TimestampMs(1)).unwrap()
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

impl Provider for StubProvider {
    fn complete(&mut self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        let step = {
            let mut state = self.state.lock().unwrap();
            state.requests.push(request.clone());
            state.script.pop_front()
        };
        match step {
            Some(Step::Respond(text)) => Ok(ModelResponse { text }),
            Some(Step::Fail(message)) => Err(ProviderError::new(message)),
            Some(Step::Gated {
                notify,
                release,
                respond,
            }) => {
                let _ = notify.send(());
                let _ = release.recv_timeout(Duration::from_secs(30));
                Ok(ModelResponse { text: respond })
            }
            None => Err(ProviderError::new("script exhausted")),
        }
    }
}

#[test]
fn one_turn_records_context_title_and_boundary() {
    let fixture = Fixture::new();
    let stub = StubProvider::scripted(vec![
        Step::Respond("first reply".into()),
        Step::Respond("second reply".into()),
    ]);
    let mut runner = fixture.runner(stub.clone());
    runner.submit("hello there", TimestampMs(10)).unwrap();
    let completed = runner.run_turns(&mut clock(20)).unwrap();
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
    assert_eq!(
        stub.requests()[0].messages,
        vec![lh_core::provider::ModelMessage {
            role: Role::User,
            text: "hello there".into()
        }]
    );
    let store = fixture.store();
    let metadata = store.metadata().unwrap();
    assert_eq!(metadata.title.as_deref(), Some("hello there"));
    assert_eq!(metadata.active_leaf, Some(turn.boundary_entry.ordinal));
    let input = store.input(AdmissionSeq(1)).unwrap().unwrap();
    assert_eq!(
        input.state,
        InputState::Delivered {
            entry: turn.user_entries[0].ordinal,
            at: TimestampMs(21)
        }
    );
    assert!(
        store
            .pending_inputs_after(None, 10.try_into().unwrap())
            .unwrap()
            .is_empty()
    );
    let context = store.open_live_context().unwrap().unwrap();
    assert_eq!(context.reason, ContextReason::Creation);
    assert_eq!(context.start_entry, turn.user_entries[0].ordinal);
    drop(runner);

    let mut runner = fixture.runner(stub);
    runner.submit("more", TimestampMs(30)).unwrap();
    let completed = runner.run_turns(&mut clock(40)).unwrap();
    assert_eq!(completed.len(), 1);
    let reopened_context = fixture.store().open_live_context().unwrap().unwrap();
    assert_eq!(reopened_context.sequence, context.sequence);
}

#[test]
fn pending_inputs_promote_to_own_messages_in_one_turn() {
    let fixture = Fixture::new();
    let stub = StubProvider::scripted(vec![Step::Respond("reply".into())]);
    let mut runner = fixture.runner(stub.clone());
    for text in ["one", "two", "three"] {
        runner.submit(text, TimestampMs(10)).unwrap();
    }
    let completed = runner.run_turns(&mut clock(20)).unwrap();
    assert_eq!(completed.len(), 1);
    let turn = &completed[0];
    let texts: Vec<_> = turn
        .user_entries
        .iter()
        .map(|entry| payload_text(&entry.payload).unwrap())
        .collect();
    assert_eq!(texts, ["one", "two", "three"]);
    for (index, entry) in turn.user_entries.iter().enumerate() {
        let input = store_input(&fixture, index as i64 + 1);
        assert_eq!(
            input.state,
            InputState::Delivered {
                entry: entry.ordinal,
                at: TimestampMs(21)
            }
        );
    }
    let requests = stub.requests();
    let roles: Vec<_> = requests[0]
        .messages
        .iter()
        .map(|message| (message.role, message.text.as_str()))
        .collect();
    assert_eq!(
        roles,
        [
            (Role::User, "one"),
            (Role::User, "two"),
            (Role::User, "three")
        ]
    );
}

#[test]
fn mid_turn_input_rides_the_next_turn_as_its_own_message() {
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
    let mut runner = fixture.runner(stub.clone());
    runner.submit("first", TimestampMs(10)).unwrap();
    let mut submitter = runner.submit_handle(TimestampMs(15)).unwrap();
    let handle = std::thread::spawn(move || {
        let mut clock = clock(20);
        runner.run_turns(&mut clock)
    });
    called_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("provider call started");
    submitter.submit("second", TimestampMs(30)).unwrap();
    submitter.submit("third", TimestampMs(31)).unwrap();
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
    let roles: Vec<_> = requests[1]
        .messages
        .iter()
        .map(|message| (message.role, message.text.as_str()))
        .collect();
    assert_eq!(
        roles,
        [
            (Role::User, "first"),
            (Role::Assistant, "first reply"),
            (Role::User, "second"),
            (Role::User, "third")
        ]
    );
}

#[test]
fn provider_failure_leaves_an_incomplete_turn_without_losing_input() {
    let fixture = Fixture::new();
    let stub = StubProvider::scripted(vec![
        Step::Fail("network down".into()),
        Step::Respond("later reply".into()),
    ]);
    let mut runner = fixture.runner(stub.clone());
    runner.submit("first", TimestampMs(10)).unwrap();
    let error = runner.run_turns(&mut clock(20)).unwrap_err();
    assert!(
        matches!(error, RunnerError::Provider(ref failure) if failure.message == "network down")
    );
    let store = fixture.store();
    let entries = store.entries_after(None, 10.try_into().unwrap()).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].kind, EntryKind::UserMessage);
    assert!(
        store
            .pending_inputs_after(None, 10.try_into().unwrap())
            .unwrap()
            .is_empty()
    );
    drop(store);

    runner.submit("follow-up", TimestampMs(40)).unwrap();
    let completed = runner.run_turns(&mut clock(50)).unwrap();
    assert_eq!(completed.len(), 1);
    let requests = stub.requests();
    let roles: Vec<_> = requests[1]
        .messages
        .iter()
        .map(|message| (message.role, message.text.as_str()))
        .collect();
    assert_eq!(roles, [(Role::User, "first"), (Role::User, "follow-up")]);
}

#[test]
fn request_follows_the_active_branch_not_ordinal_order() {
    let fixture = Fixture::new();
    let stub = StubProvider::scripted(vec![
        Step::Respond("first reply".into()),
        Step::Respond("branch reply".into()),
    ]);
    let mut runner = fixture.runner(stub.clone());
    runner.submit("root", TimestampMs(10)).unwrap();
    let first = runner.run_turns(&mut clock(20)).unwrap();
    let user_root = first[0].user_entries[0].ordinal;
    let mut store = fixture.store();
    store
        .set_active_leaf(Some(user_root), TimestampMs(30))
        .unwrap();
    drop(store);
    runner.submit("branch", TimestampMs(40)).unwrap();
    let completed = runner.run_turns(&mut clock(50)).unwrap();
    assert_eq!(completed.len(), 1);
    let requests = stub.requests();
    let roles: Vec<_> = requests[1]
        .messages
        .iter()
        .map(|message| (message.role, message.text.as_str()))
        .collect();
    assert_eq!(roles, [(Role::User, "root"), (Role::User, "branch")]);
}

#[test]
fn claim_rolls_back_every_entry_and_delivery_on_failure() {
    let fixture = Fixture::new();
    let stub = StubProvider::scripted(vec![Step::Respond("reply".into())]);
    let mut runner = fixture.runner(stub);
    runner.submit("one", TimestampMs(10)).unwrap();
    runner.submit("two", TimestampMs(11)).unwrap();
    let connection = Connection::open(fixture.db()).unwrap();
    connection
        .execute_batch(
            "CREATE TRIGGER reject_second_entry BEFORE INSERT ON message_entry
             WHEN (SELECT COUNT(*) FROM message_entry) >= 1
             BEGIN SELECT RAISE(ABORT, 'injected failure'); END;",
        )
        .unwrap();
    drop(connection);
    assert!(runner.run_turns(&mut clock(20)).is_err());
    let store = fixture.store();
    assert!(
        store
            .entries_after(None, 10.try_into().unwrap())
            .unwrap()
            .is_empty()
    );
    let pending: Vec<_> = store
        .pending_inputs_after(None, 10.try_into().unwrap())
        .unwrap()
        .into_iter()
        .map(|input| input.payload)
        .collect();
    assert_eq!(pending.len(), 2);
    drop(store);
    let connection = Connection::open(fixture.db()).unwrap();
    connection
        .execute_batch("DROP TRIGGER reject_second_entry;")
        .unwrap();
    drop(connection);
}

#[test]
fn empty_input_is_refused_without_admission() {
    let fixture = Fixture::new();
    let mut runner = fixture.runner(StubProvider::scripted(Vec::new()));
    assert!(matches!(
        runner.submit("", TimestampMs(10)),
        Err(RunnerError::EmptyInput)
    ));
    let store = fixture.store();
    assert!(
        store
            .pending_inputs_after(None, 10.try_into().unwrap())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn second_runner_in_the_same_process_is_refused_busy() {
    let fixture = Fixture::new();
    let runner = fixture.runner(StubProvider::scripted(Vec::new()));
    let result = SessionRunner::open(
        &fixture.sessions,
        &fixture.id,
        Box::new(StubProvider::scripted(Vec::new())),
        TimestampMs(5),
    );
    assert!(matches!(result, Err(RunnerError::Busy { .. })));
    drop(runner);
    SessionRunner::open(
        &fixture.sessions,
        &fixture.id,
        Box::new(StubProvider::scripted(Vec::new())),
        TimestampMs(6),
    )
    .unwrap();
}

#[test]
fn title_comes_from_the_first_user_message_and_stays() {
    let fixture = Fixture::new();
    let long = "x".repeat(150);
    let stub = StubProvider::scripted(vec![Step::Respond("r1".into()), Step::Respond("r2".into())]);
    let mut runner = fixture.runner(stub);
    runner.submit(&long, TimestampMs(10)).unwrap();
    runner.run_turns(&mut clock(20)).unwrap();
    runner
        .submit("short second message", TimestampMs(30))
        .unwrap();
    runner.run_turns(&mut clock(40)).unwrap();
    assert_eq!(
        fixture.store().metadata().unwrap().title,
        Some("x".repeat(100))
    );
}

fn store_input(fixture: &Fixture, sequence: i64) -> lh_core::session_store::DurableInput {
    fixture
        .store()
        .input(AdmissionSeq(sequence))
        .unwrap()
        .unwrap()
}
