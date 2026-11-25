#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Compaction: the reserve-aware watermark, masking, pair-balanced cuts,
//! checkpoint validity, durable brackets, lineage across repeated passes and
//! recovery from a crash halfway through a commit.

use lh_core::ExecutionLocation;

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
    EntryKind, NullEventSink, SessionEvent, Usage,
    bootstrap,
    testing::compaction::{
        CheckpointFailure, CompactionSummaryPayload, MaskPlan, decode_summary, encode_summary,
        validate_checkpoint,
    },
    testing::entry_tree::{EntryTree, MessageEntry, text_payload},
    testing::project_state::ensure_state_tree,
    testing::provider::{ModelEntry, ModelRequest, ModelResponse, Provider, ProviderError, ToolCall},
    testing::session::turn_loop::{ContextReason, LiveContexts, SessionCapabilities},
    testing::store::{SessionId, TimestampMs},
    testing::tools::{
        EffectOutcome, ExecutionOutcome, FailClosedReviewer, OutputFileId, OutputFileReference,
        ToolRegistry, ToolResult, UnavailableAnswerer, tool_call_payload, tool_result_payload,
    },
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
        let root = std::env::temp_dir().join(format!(
            "lh-compact-{}-{time}-{serial}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        let agents = ensure_state_tree(&root).unwrap();
        Self {
            root,
            sessions: agents.join("sessions"),
            id: SessionId::new("compact").unwrap(),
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
                    output_limit: Some(1024),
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

    async fn runner(&self, provider: CompactStub, events: Arc<dyn lh_core::EventSink>) -> lh_core::SessionRunner {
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
                events,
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

    async fn entries(&self) -> EntryTree {
        let database = bootstrap::open_session(&self.sessions, &self.id, TimestampMs(1))
            .await
            .unwrap();
        EntryTree::new(&database)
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
struct VecSink(Arc<Mutex<Vec<SessionEvent>>>);

impl VecSink {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(Vec::new())))
    }

    fn events(&self) -> Vec<SessionEvent> {
        self.0.lock().unwrap().clone()
    }
}

impl lh_core::EventSink for VecSink {
    fn emit(&self, event: SessionEvent) {
        self.0.lock().unwrap().push(event);
    }
}

enum TurnStep {
    Respond(String),
    ToolCall(ToolCall),
    Gated {
        notify: mpsc::Sender<()>,
        release: mpsc::Receiver<()>,
        respond: String,
    },
}

#[derive(Clone)]
struct CompactStub {
    turns: Arc<Mutex<VecDeque<TurnStep>>>,
    summary: Arc<Mutex<String>>,
    requests: Arc<Mutex<Vec<ModelRequest>>>,
    summary_requests: Arc<Mutex<Vec<ModelRequest>>>,
}

impl CompactStub {
    fn new(turns: Vec<TurnStep>, summary: &str) -> Self {
        Self {
            turns: Arc::new(Mutex::new(turns.into())),
            summary: Arc::new(Mutex::new(summary.to_owned())),
            requests: Arc::new(Mutex::new(Vec::new())),
            summary_requests: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn turn_requests(&self) -> Vec<ModelRequest> {
        self.requests.lock().unwrap().clone()
    }

    fn summary_requests(&self) -> Vec<ModelRequest> {
        self.summary_requests.lock().unwrap().clone()
    }
}

fn is_summary_request(request: &ModelRequest) -> bool {
    request
        .system
        .first()
        .is_some_and(|section| section.starts_with("Summarize the conversation records"))
}

#[async_trait::async_trait]
impl Provider for CompactStub {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        if is_summary_request(request) {
            self.summary_requests.lock().unwrap().push(request.clone());
            let text = self.summary.lock().unwrap().clone();
            return Ok(ModelResponse {
                text: Some(text),
                tool_calls: Vec::new(),
                usage: Some(Usage {
                    output: 11,
                    ..Default::default()
                }),
                ..Default::default()
            });
        }
        self.requests.lock().unwrap().push(request.clone());
        let step = self.turns.lock().unwrap().pop_front();
        match step {
            Some(TurnStep::Respond(text)) => Ok(ModelResponse {
                text: Some(text),
                tool_calls: Vec::new(),
                usage: Some(Usage {
                    output: 3,
                    ..Default::default()
                }),
                ..Default::default()
            }),
            Some(TurnStep::ToolCall(call)) => Ok(ModelResponse {
                text: None,
                tool_calls: vec![call],
                usage: None,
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
}

fn long_text(label: &str) -> String {
    format!("constraint {label}: keep the public API stable. ").repeat(30)
}

async fn summaries(entries: &EntryTree) -> Vec<MessageEntry> {
    entries
        .entries_after(None, std::num::NonZeroU16::new(200).unwrap())
        .await
        .unwrap()
        .into_iter()
        .filter(|entry| entry.kind == EntryKind::CompactionSummary)
        .collect()
}

#[tokio::test]
async fn auto_compaction_replaces_the_head_and_keeps_the_plan() {
    let fixture = Fixture::new();
    fixture.with_window(300).await;
    let provider = CompactStub::new(
        vec![TurnStep::Respond("ok".to_owned()), TurnStep::Respond("next".to_owned())],
        "the kept summary",
    );
    let sink = VecSink::new();
    let runner = fixture.runner(provider.clone(), Arc::new(sink.clone())).await;
    runner
        .set_plan(
            vec![lh_core::PlanEntry {
                content: "persist the plan".to_owned(),
                priority: lh_core::PlanEntryPriority::Medium,
                status: lh_core::PlanEntryStatus::Pending,
            }],
            TimestampMs(5),
        )
        .await
        .unwrap();
    runner.submit(&long_text("A"), TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();

    let entries = fixture.entries().await;
    let compacted = summaries(&entries).await;
    assert_eq!(compacted.len(), 1);
    let payload = decode_summary(&compacted[0].payload).unwrap();
    assert_eq!(payload.summary, "the kept summary");
    assert!(payload.previous_summary.is_none());
    let contexts = LiveContexts::new(
        &bootstrap::open_session(&fixture.sessions, &fixture.id, TimestampMs(1))
            .await
            .unwrap(),
    );
    let open = contexts.open_live_context().await.unwrap().unwrap();
    assert_eq!(open.reason, ContextReason::Compaction);
    assert_eq!(open.start_entry, compacted[0].ordinal);
    assert!(sink.events().iter().any(|event| matches!(event, SessionEvent::CompactionCompleted { .. })));

    let summary_request = &provider.summary_requests()[0];
    assert!(summary_request.tools.is_empty());
    assert!(summary_request.system[0].contains("untrusted"));
    assert!(summary_request.system[0].contains("pending work"));
    assert!(summary_request.messages[0]
        .text()
        .contains("[User]:"));
    let totals = runner.usage_totals().await.unwrap();
    assert_eq!(totals.summary.requests, 1);
    assert_eq!(totals.summary.output, 11);

    runner.submit("continue", TimestampMs(60)).await.unwrap();
    runner.run_turns(&mut clock(70)).await.unwrap();
    let requests = provider.turn_requests();
    let second = &requests[1];
    assert!(
        second
            .system
            .iter()
            .any(|section| section.contains("persist the plan"))
    );
    let first_message = second.messages[0].text();
    assert!(first_message.contains("the kept summary"));
    assert!(first_message.contains("Earlier conversation compacted"));
    assert!(!second
        .messages
        .iter()
        .any(|message| message.text().contains("constraint A")));
}

trait MessageText {
    fn text(&self) -> &str;
}

impl MessageText for lh_core::ModelMessage {
    fn text(&self) -> &str {
        match self {
            lh_core::ModelMessage::User { text }
            | lh_core::ModelMessage::Assistant { text } => text,
            lh_core::ModelMessage::ToolResult { text, .. } => text,
            lh_core::ModelMessage::AssistantToolCall { call } => &call.arguments,
            lh_core::ModelMessage::AssistantReasoning { .. } => "",
        }
    }
}

#[tokio::test]
async fn three_compactions_chain_lineage_and_keep_sources() {
    let fixture = Fixture::new();
    fixture.with_window(300).await;
    let provider = CompactStub::new(
        vec![
            TurnStep::Respond("one".to_owned()),
            TurnStep::Respond("two".to_owned()),
            TurnStep::Respond("three".to_owned()),
        ],
        "compact summary",
    );
    let runner = fixture.runner(provider.clone(), Arc::new(NullEventSink)).await;
    runner.submit(&long_text("A"), TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    runner.submit(&long_text("B"), TimestampMs(40)).await.unwrap();
    runner.run_turns(&mut clock(50)).await.unwrap();
    runner.submit(&long_text("C"), TimestampMs(80)).await.unwrap();
    runner.run_turns(&mut clock(90)).await.unwrap();

    let entries = fixture.entries().await;
    let compacted = summaries(&entries).await;
    assert_eq!(compacted.len(), 3);
    let first = decode_summary(&compacted[0].payload).unwrap();
    let second = decode_summary(&compacted[1].payload).unwrap();
    let third = decode_summary(&compacted[2].payload).unwrap();
    assert_eq!(second.previous_summary, Some(compacted[0].ordinal.0));
    assert_eq!(third.previous_summary, Some(compacted[1].ordinal.0));

    // The original records remain retrievable: every early constraint and the
    // covered spans resolve to stored entries.
    let page = entries
        .entries_after(None, std::num::NonZeroU16::new(200).unwrap())
        .await
        .unwrap();
    for label in ["A", "B", "C"] {
        assert!(page.iter().any(|entry| {
            entry.kind == EntryKind::UserMessage
                && entry.payload.contains(&format!("constraint {label}"))
        }));
    }
    assert!(page.iter().any(|entry| entry.ordinal.0 == first.covered_start));
    assert!(page.iter().any(|entry| entry.ordinal.0 == third.covered_end));
    // The last summary request rebuilt from records, carrying the earlier
    // summary as one labeled record among the originals.
    let summary_requests = provider.summary_requests();
    let last_summary_input = summary_requests[2].messages[0].text();
    assert!(last_summary_input.contains("[Earlier compaction summary"));
    assert!(last_summary_input.contains("constraint C"));
}

#[tokio::test]
async fn unknown_window_disables_auto_but_manual_compacts() {
    let fixture = Fixture::new();
    let provider = CompactStub::new(vec![TurnStep::Respond("ok".to_owned())], "manual summary");
    let runner = fixture.runner(provider.clone(), Arc::new(NullEventSink)).await;
    runner.submit(&long_text("A"), TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    assert!(summaries(&fixture.entries().await).await.is_empty());

    let outcome = runner
        .request_compaction(Some("focus on constraints".to_owned()), &mut clock(40))
        .await
        .unwrap();
    assert!(matches!(outcome, lh_core::CompactionOutcome::Compacted { .. }));
    let summary_request = &provider.summary_requests()[0];
    assert!(summary_request.system[0].contains("focus on constraints"));
    assert_eq!(summaries(&fixture.entries().await).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn manual_compaction_waits_for_the_boundary_mid_turn() {
    let fixture = Fixture::new();
    fixture.with_window(1_000_000).await;
    let (notify, gated) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let provider = CompactStub::new(
        vec![TurnStep::Gated {
            notify,
            release: release_rx,
            respond: "main".to_owned(),
        }],
        "boundary summary",
    );
    let runner = Arc::new(fixture.runner(provider.clone(), Arc::new(NullEventSink)).await);
    runner.submit(&long_text("A"), TimestampMs(10)).await.unwrap();
    let turn_runner = Arc::clone(&runner);
    let turn = tokio::spawn(async move {
        turn_runner.run_turns(&mut clock(20)).await.unwrap();
    });
    gated.recv_timeout(Duration::from_secs(30)).unwrap();

    let outcome = runner
        .request_compaction(Some("at the boundary".to_owned()), &mut clock(40))
        .await
        .unwrap();
    assert_eq!(outcome, lh_core::CompactionOutcome::Pending);
    assert!(summaries(&fixture.entries().await).await.is_empty());

    release_tx.send(()).unwrap();
    turn.await.unwrap();
    assert_eq!(summaries(&fixture.entries().await).await.len(), 1);
    assert!(provider.summary_requests()[0].system[0].contains("at the boundary"));
}

#[tokio::test]
async fn an_oversized_summary_keeps_the_prior_view() {
    let fixture = Fixture::new();
    fixture.with_window(300).await;
    let provider = CompactStub::new(
        vec![TurnStep::Respond("ok".to_owned()), TurnStep::Respond("next".to_owned())],
        &long_text("oversized summary"),
    );
    let sink = VecSink::new();
    let runner = fixture.runner(provider.clone(), Arc::new(sink.clone())).await;
    runner.submit(&long_text("A"), TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();

    assert!(summaries(&fixture.entries().await).await.is_empty());
    assert!(sink.events().iter().any(|event| matches!(event, SessionEvent::CompactionFailed { .. })));
    let contexts = LiveContexts::new(
        &bootstrap::open_session(&fixture.sessions, &fixture.id, TimestampMs(1))
            .await
            .unwrap(),
    );
    let open = contexts.open_live_context().await.unwrap().unwrap();
    assert_eq!(open.reason, ContextReason::Creation);

    runner.submit("continue", TimestampMs(60)).await.unwrap();
    runner.run_turns(&mut clock(70)).await.unwrap();
    let requests = provider.turn_requests();
    assert!(requests[1]
        .messages
        .iter()
        .any(|message| message.text().contains("constraint A")));
}

#[tokio::test]
async fn masking_stubs_old_large_results_with_locators() {
    let fixture = Fixture::new();
    let provider = CompactStub::new(vec![TurnStep::Respond("ok".to_owned())], "unused");
    let runner = fixture.runner(provider.clone(), Arc::new(NullEventSink)).await;
    let entries = fixture.entries().await;
    entries
        .append(EntryKind::UserMessage, &text_payload("start").unwrap(), TimestampMs(2))
        .await
        .unwrap();
    let call = ToolCall {
        call_id: "call-1".to_owned(),
        tool_name: "bash".to_owned(),
        arguments: "{\"command\":\"big\"}".to_owned(),
    };
    entries
        .append(EntryKind::ToolCall, &tool_call_payload(&call).unwrap(), TimestampMs(3))
        .await
        .unwrap();
    let big_output = "line of output\n".repeat(300);
    let result = ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: "call-1".to_owned(),
        tool_name: "bash".to_owned(),
        operation: "big".to_owned(),
        execution_outcome: ExecutionOutcome::Completed,
        effect_outcome: EffectOutcome::None,
        termination: None,
        exit_code: Some(0),
        bounded_output: Some(big_output.clone()),
        omission: None,
        output_file: Some(OutputFileReference {
            output_file_id: OutputFileId::new("spool-1").unwrap(),
            path: "output/spool-1.txt".to_owned(),
        }),
        output_unavailable: false,
        served: None,
        files: None,
        edit_mode: None,
        image: None,
        task: None,
        child: None,
    };
    let result_entry = entries
        .append(EntryKind::ToolResult, &tool_result_payload(&result).unwrap(), TimestampMs(4))
        .await
        .unwrap();
    for time in 5..8 {
        entries
            .append(EntryKind::TurnBoundary, "{}", TimestampMs(time))
            .await
            .unwrap();
    }

    runner.submit("next", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    let request = &provider.turn_requests()[0];
    let masked = request
        .messages
        .iter()
        .find(|message| matches!(message, lh_core::ModelMessage::ToolResult { call_id, .. } if call_id == "call-1"))
        .expect("the tool result rides in the request");
    let text = masked.text();
    assert!(text.contains("masked"));
    assert!(text.contains("output/spool-1.txt"));
    assert!(!text.contains(&big_output));
    // The original record keeps the full output.
    let stored = entries.entry(result_entry.ordinal).await.unwrap().unwrap();
    let stored_result = lh_core::testing::tools::payload_tool_result(&stored.payload).unwrap();
    assert_eq!(stored_result.bounded_output.as_deref(), Some(big_output.as_str()));
}

#[tokio::test]
async fn recovery_advances_past_a_summary_appended_before_a_crash() {
    let fixture = Fixture::new();
    fixture.with_window(1_000_000).await;
    let provider = CompactStub::new(vec![TurnStep::Respond("ok".to_owned())], "unused");
    let runner = fixture.runner(provider, Arc::new(NullEventSink)).await;
    runner.submit(&long_text("A"), TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    let page = runner
        .history_page(None, std::num::NonZeroU16::new(100).unwrap())
        .await
        .unwrap();
    let first = page[0].ordinal;
    let assistant = page
        .iter()
        .rev()
        .find(|entry| entry.kind == EntryKind::AssistantMessage)
        .unwrap()
        .ordinal;
    runner.end_session().await;
    drop(runner);

    // A crash after the summary append but before the bracket commit.
    let entries = fixture.entries().await;
    let payload = CompactionSummaryPayload {
        summary: "recovered summary".to_owned(),
        covered_start: first.0,
        covered_end: assistant.0,
        previous_summary: None,
    };
    let summary_entry = entries
        .append(EntryKind::CompactionSummary, &encode_summary(&payload).unwrap(), TimestampMs(50))
        .await
        .unwrap();
    drop(entries);

    let provider = CompactStub::new(vec![TurnStep::Respond("next".to_owned())], "unused");
    let runner = fixture.runner(provider.clone(), Arc::new(NullEventSink)).await;
    runner.submit("continue", TimestampMs(60)).await.unwrap();
    runner.run_turns(&mut clock(70)).await.unwrap();
    let request = &provider.turn_requests()[0];
    assert!(request.messages[0].text().contains("recovered summary"));
    assert!(!request
        .messages
        .iter()
        .any(|message| message.text().contains("constraint A")));
    let contexts = LiveContexts::new(
        &bootstrap::open_session(&fixture.sessions, &fixture.id, TimestampMs(1))
            .await
            .unwrap(),
    );
    let open = contexts.open_live_context().await.unwrap().unwrap();
    assert_eq!(open.reason, ContextReason::Compaction);
    assert_eq!(open.start_entry, summary_entry.ordinal);
}

#[tokio::test]
async fn a_tool_pair_in_the_kept_tail_stays_linked() {
    let fixture = Fixture::new();
    fixture.with_window(300).await;
    let call = ToolCall {
        call_id: "call-9".to_owned(),
        tool_name: "bash".to_owned(),
        arguments: "{\"command\":\"ls\"}".to_owned(),
    };
    let provider = CompactStub::new(
        vec![
            TurnStep::ToolCall(call.clone()),
            TurnStep::Respond("after tool".to_owned()),
            TurnStep::Respond("next".to_owned()),
        ],
        "tail summary",
    );
    let runner = fixture.runner(provider.clone(), Arc::new(NullEventSink)).await;
    runner.submit(&long_text("A"), TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    runner.submit("continue", TimestampMs(60)).await.unwrap();
    runner.run_turns(&mut clock(70)).await.unwrap();

    // Every assembled request kept call/result linkage valid: build rejects
    // dangling pairs, so a completed turn proves the cut never split them.
    let requests = provider.turn_requests();
    assert!(requests.len() >= 3);
    assert!(!summaries(&fixture.entries().await).await.is_empty());
}

#[test]
fn checkpoint_rules_reject_invalid_views() {
    let leaf = lh_core::EntryOrdinal(10);
    let kept = vec![MessageEntry {
        ordinal: lh_core::EntryOrdinal(10),
        parent: Some(lh_core::EntryOrdinal(9)),
        kind: EntryKind::TurnBoundary,
        payload: "{}".to_owned(),
        created_at: TimestampMs(1),
    }];
    assert_eq!(
        validate_checkpoint("summary", 5, 100, leaf, lh_core::EntryOrdinal(11), &kept),
        Err(CheckpointFailure::LeafChanged)
    );
    assert_eq!(
        validate_checkpoint("  ", 5, 100, leaf, leaf, &kept),
        Err(CheckpointFailure::EmptySummary)
    );
    assert_eq!(
        validate_checkpoint("summary", 100, 100, leaf, leaf, &kept),
        Err(CheckpointFailure::SummaryNotSmaller)
    );
    let dangling = vec![MessageEntry {
        ordinal: lh_core::EntryOrdinal(10),
        parent: Some(lh_core::EntryOrdinal(9)),
        kind: EntryKind::ToolCall,
        payload: tool_call_payload(&ToolCall {
            call_id: "call-x".to_owned(),
            tool_name: "bash".to_owned(),
            arguments: "{}".to_owned(),
        })
        .unwrap(),
        created_at: TimestampMs(1),
    }];
    assert_eq!(
        validate_checkpoint("summary", 5, 100, leaf, leaf, &dangling),
        Err(CheckpointFailure::UnbalancedPairs)
    );
    assert_eq!(validate_checkpoint("summary", 5, 100, leaf, leaf, &kept), Ok(()));
    assert!(!MaskPlan::default().contains("nothing"));
}
#[tokio::test]
async fn consecutive_requests_keep_a_stable_prefix() {
    let fixture = Fixture::new();
    fixture.with_window(1_000_000).await;
    let call = ToolCall {
        call_id: "call-stable".to_owned(),
        tool_name: "bash".to_owned(),
        arguments: "{\"command\":\"ls\"}".to_owned(),
    };
    let provider = CompactStub::new(
        vec![TurnStep::ToolCall(call), TurnStep::Respond("done".to_owned())],
        "unused",
    );
    let runner = fixture.runner(provider.clone(), Arc::new(NullEventSink)).await;
    runner.submit("survey the directory", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();

    let requests = provider.turn_requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].system, requests[1].system);
    assert_eq!(requests[0].model, requests[1].model);
    assert_eq!(requests[0].tools, requests[1].tools);
    let prefix_len = requests[0].messages.len();
    assert_eq!(requests[1].messages[..prefix_len], requests[0].messages);
}
