#![allow(clippy::unwrap_used, clippy::expect_used)]

use lh_core::ExecutionLocation;

use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::NullEventSink;
use lh_core::{
    bootstrap,
    testing::entry_tree::{EntryKind, EntryOrdinal, EntryTree},
    testing::project_state::ensure_state_tree,
    testing::provider::{
        ModelMessage, ModelRequest, ModelResponse, Provider, ProviderError, ToolCall,
    },
    testing::request_construction::RequestConstructionError,
    testing::session::turn_loop::{SessionCapabilities, SessionRunner, TurnLoopError},
    testing::store::{SessionId, TimestampMs},
    testing::tools::{
        ByteCount, EffectOutcome, ExecutionOutcome, FailClosedReviewer, Omission, OutputFile,
        OutputFileId, OutputFileReference, OutputFiles, ReachedLimit, ToolRegistry, ToolResult,
        UnavailableAnswerer, payload_tool_result, render_tool_result, tool_call_payload,
        tool_result_payload,
    },
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    root: PathBuf,
    id: SessionId,
}

struct Stores {
    entries: EntryTree,
    outputs: OutputFiles,
}

impl Fixture {
    fn new() -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "lh-tool-results-{}-{time}-{serial}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        ensure_state_tree(&root).unwrap();
        Self {
            root,
            id: SessionId::new("results").unwrap(),
        }
    }

    async fn stores(&self) -> Stores {
        let database = bootstrap::open_session(
            &lh_core::testing::project_state::sessions_directory(&self.root),
            &self.id,
            TimestampMs(0),
        )
        .await
        .unwrap();
        Stores {
            entries: EntryTree::new(&database),
            outputs: OutputFiles::new(&database),
        }
    }

    async fn runner(&self, provider: RecordedProvider) -> SessionRunner {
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

#[derive(Clone, Default)]
struct RecordedProvider {
    requests: Arc<Mutex<Vec<ModelRequest>>>,
}

#[async_trait::async_trait]
impl Provider for RecordedProvider {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        self.requests.lock().unwrap().push(request.clone());
        Ok(ModelResponse {
            text: Some("acknowledged".into()),
            tool_calls: Vec::new(),
            usage: None,
            ..Default::default()
        })
    }
}

fn invalid_transcript(error: TurnLoopError) -> EntryOrdinal {
    match error {
        TurnLoopError::RequestConstruction(RequestConstructionError::InvalidTranscript {
            ordinal,
        }) => ordinal,
        other => panic!("expected InvalidTranscript, got {other}"),
    }
}

#[tokio::test]
async fn every_execution_and_effect_outcome_round_trips_through_storage() {
    let fixture = Fixture::new();
    let executions = [
        ExecutionOutcome::Completed,
        ExecutionOutcome::Running,
        ExecutionOutcome::Rejected,
        ExecutionOutcome::Failed,
        ExecutionOutcome::Unknown,
    ];
    let effects = [
        EffectOutcome::None,
        EffectOutcome::Committed,
        EffectOutcome::Partial,
        EffectOutcome::Possible,
        EffectOutcome::Unknown,
    ];
    let stores = fixture.stores().await;
    let mut expected = Vec::new();
    let mut ordinals = Vec::new();
    for (i, execution_outcome) in executions.iter().enumerate() {
        for (j, effect_outcome) in effects.iter().enumerate() {
            let result = ToolResult {
                execution_location: ExecutionLocation::Host,
                call_id: format!("call-{i}-{j}"),
                tool_name: "bash".into(),
                operation: format!("run {i}-{j}"),
                execution_outcome: *execution_outcome,
                effect_outcome: *effect_outcome,
                termination: None,
                exit_code: (j % 2 == 0).then_some(i as i32),
                bounded_output: (i % 2 == 0).then(|| format!("output {i}-{j}")),
                omission: (j % 2 == 1).then_some(Omission {
                    reached_limit: if i % 2 == 0 {
                        ReachedLimit::Lines
                    } else {
                        ReachedLimit::Bytes
                    },
                    omitted_lines: 12,
                    omitted_bytes: 3400,
                    first_line_partial: false,
                }),
                output_file: ((i + j) % 3 == 0).then(|| OutputFileReference {
                    output_file_id: OutputFileId::new(format!("out-{i}-{j}")).unwrap(),
                    path: format!("out-{i}-{j}.log"),
                }),
                output_unavailable: false,
                served: None,
                files: None,
                edit_mode: None,
                image: None,
                task: None,
                child: None,
            };
            let payload = tool_result_payload(&result).unwrap();
            let entry = stores
                .entries
                .append(EntryKind::ToolResult, &payload, TimestampMs(10))
                .await
                .unwrap();
            ordinals.push(entry.ordinal);
            expected.push(result);
        }
    }
    let stores = fixture.stores().await;
    for (ordinal, result) in ordinals.into_iter().zip(expected) {
        let entry = stores.entries.entry(ordinal).await.unwrap().unwrap();
        assert_eq!(entry.kind, EntryKind::ToolResult);
        assert_eq!(payload_tool_result(&entry.payload).unwrap(), result);
    }
}

#[tokio::test]
async fn output_file_reference_round_trips_and_resolves() {
    let fixture = Fixture::new();
    let id = OutputFileId::new("run-1").unwrap();
    let output = OutputFile {
        id: id.clone(),
        path: "run-1.out".into(),
        byte_count: ByteCount(43210),
        created_at: TimestampMs(10),
    };
    let result = ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: "call-1".into(),
        tool_name: "bash".into(),
        operation: "cargo test".into(),
        execution_outcome: ExecutionOutcome::Completed,
        effect_outcome: EffectOutcome::Committed,
        termination: None,
        exit_code: Some(0),
        bounded_output: Some("test result: ok".into()),
        omission: Some(Omission {
            reached_limit: ReachedLimit::Lines,
            omitted_lines: 12,
            omitted_bytes: 3400,
            first_line_partial: false,
        }),
        output_file: Some(OutputFileReference {
            output_file_id: id,
            path: "run-1.out".into(),
        }),
        output_unavailable: false,
        served: None,
        files: None,
        edit_mode: None,
        image: None,
        task: None,
        child: None,
    };
    let stores = fixture.stores().await;
    stores.outputs.record(&output).await.unwrap();
    let entry = stores
        .entries
        .append(
            EntryKind::ToolResult,
            &tool_result_payload(&result).unwrap(),
            TimestampMs(11),
        )
        .await
        .unwrap();
    let stores = fixture.stores().await;
    let stored = stores.entries.entry(entry.ordinal).await.unwrap().unwrap();
    let decoded = payload_tool_result(&stored.payload).unwrap();
    assert_eq!(decoded, result);
    let reference = decoded.output_file.as_ref().unwrap();
    assert_eq!(
        stores
            .outputs
            .output_file(&reference.output_file_id)
            .await
            .unwrap(),
        Some(output)
    );
    assert!(render_tool_result(&decoded).contains("Full output: run-1.out"));
}

#[tokio::test]
async fn tool_results_render_into_the_request_as_call_linked_tool_messages() {
    let fixture = Fixture::new();
    let call = ToolCall {
        call_id: "call-9".into(),
        tool_name: "read".into(),
        arguments: "{}".into(),
    };
    let result = ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: "call-9".into(),
        tool_name: "read".into(),
        operation: "src/lib.rs".into(),
        execution_outcome: ExecutionOutcome::Completed,
        effect_outcome: EffectOutcome::None,
        termination: None,
        exit_code: None,
        bounded_output: Some("fn main() {}".into()),
        omission: None,
        output_file: None,
        output_unavailable: false,
        served: None,
        files: None,
        edit_mode: None,
        image: None,
        task: None,
        child: None,
    };
    let stores = fixture.stores().await;
    stores
        .entries
        .append(
            EntryKind::ToolCall,
            &tool_call_payload(&call).unwrap(),
            TimestampMs(1),
        )
        .await
        .unwrap();
    stores
        .entries
        .append(
            EntryKind::ToolResult,
            &tool_result_payload(&result).unwrap(),
            TimestampMs(2),
        )
        .await
        .unwrap();
    let provider = RecordedProvider::default();
    let runner = fixture.runner(provider.clone()).await;
    runner.submit("continue", TimestampMs(3)).await.unwrap();
    runner.run_turns(&mut || TimestampMs(4)).await.unwrap();
    let requests = provider.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].messages,
        vec![
            ModelMessage::AssistantToolCall { call: call.clone() },
            ModelMessage::ToolResult {
                call_id: "call-9".into(),
                text: render_tool_result(&result),
                images: Vec::new(),
            },
            ModelMessage::User {
                text: "continue".into()
            },
        ]
    );
}

#[tokio::test]
async fn a_corrupt_tool_result_payload_fails_with_its_entry_ordinal() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let entry = stores
        .entries
        .append(EntryKind::ToolResult, "{}", TimestampMs(1))
        .await
        .unwrap();
    let provider = RecordedProvider::default();
    let runner = fixture.runner(provider.clone()).await;
    runner.submit("hello", TimestampMs(2)).await.unwrap();
    let error = runner.run_turns(&mut || TimestampMs(3)).await.unwrap_err();
    assert_eq!(invalid_transcript(error), entry.ordinal);
    assert!(provider.requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_tool_result_without_its_call_fails_with_its_entry_ordinal() {
    let fixture = Fixture::new();
    let result = ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: "call-9".into(),
        tool_name: "bash".into(),
        operation: "cargo test".into(),
        execution_outcome: ExecutionOutcome::Completed,
        effect_outcome: EffectOutcome::None,
        termination: None,
        exit_code: None,
        bounded_output: None,
        omission: None,
        output_file: None,
        output_unavailable: false,
        served: None,
        files: None,
        edit_mode: None,
        image: None,
        task: None,
        child: None,
    };
    let stores = fixture.stores().await;
    let entry = stores
        .entries
        .append(
            EntryKind::ToolResult,
            &tool_result_payload(&result).unwrap(),
            TimestampMs(1),
        )
        .await
        .unwrap();
    let provider = RecordedProvider::default();
    let runner = fixture.runner(provider.clone()).await;
    runner.submit("hello", TimestampMs(2)).await.unwrap();
    let error = runner.run_turns(&mut || TimestampMs(3)).await.unwrap_err();
    assert_eq!(invalid_transcript(error), entry.ordinal);
}

#[tokio::test]
async fn an_output_file_reference_without_a_registered_record_still_renders() {
    let fixture = Fixture::new();
    let result = ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: "call-1".into(),
        tool_name: "bash".into(),
        operation: "cargo test".into(),
        execution_outcome: ExecutionOutcome::Completed,
        effect_outcome: EffectOutcome::Committed,
        termination: None,
        exit_code: Some(0),
        bounded_output: None,
        omission: None,
        output_file: Some(OutputFileReference {
            output_file_id: OutputFileId::new("never-registered").unwrap(),
            path: "never-registered.log".into(),
        }),
        output_unavailable: false,
        served: None,
        files: None,
        edit_mode: None,
        image: None,
        task: None,
        child: None,
    };
    assert!(render_tool_result(&result).contains("Full output: never-registered.log"));
    let stores = fixture.stores().await;
    stores
        .entries
        .append(
            EntryKind::ToolResult,
            &tool_result_payload(&result).unwrap(),
            TimestampMs(1),
        )
        .await
        .unwrap();
    let stores = fixture.stores().await;
    assert_eq!(
        stores
            .outputs
            .output_file(&OutputFileId::new("never-registered").unwrap())
            .await
            .unwrap(),
        None
    );
}
