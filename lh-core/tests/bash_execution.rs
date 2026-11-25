#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::VecDeque,
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use lh_core::NullEventSink;
use lh_core::{
    bootstrap,
    testing::entry_tree::{EntryKind, EntryOrdinal, EntryTree, MessageEntry, payload_text},
    testing::project_state::ensure_state_tree,
    testing::provider::{
        ModelMessage, ModelRequest, ModelResponse, Provider, ProviderError, ToolCall,
    },
    testing::session::turn_loop::{SessionCapabilities, SessionRunner, TurnLoopError},
    testing::store::{SessionId, TimestampMs},
    testing::tools::{
        EffectOutcome, ExecutionOutcome, ReachedLimit, ReviewError, ReviewRequest,
        Reviewer, Termination, ToolRegistry, ToolResult, UnavailableAnswerer, Verdict,
        payload_tool_result, render_tool_result,
    },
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
            std::env::temp_dir().join(format!("lh-bash-{}-{time}-{serial}", std::process::id()));
        fs::create_dir(&root).unwrap();
        ensure_state_tree(&root).unwrap();
        Self {
            root,
            id: SessionId::new("bashrun").unwrap(),
        }
    }

    async fn entries(&self) -> EntryTree {
        let database = bootstrap::open_session(
            &lh_core::testing::project_state::sessions_directory(&self.root),
            &self.id,
            TimestampMs(0),
        )
        .await
        .unwrap();
        EntryTree::new(&database)
    }

    async fn allow_edits_configuration(&self) -> lh_core::SharedConfiguration {
        let home = self.root.join("home");
        fs::create_dir_all(&home).unwrap();
        let mut writer = bootstrap::open_configuration_writer(
            bootstrap::open_project_database(&self.root),
            bootstrap::open_user_database(&home),
            Vec::new(),
        )
        .await
        .unwrap();
        writer
            .set(
                "approval.mode",
                "allow_edits",
                lh_core::WriteScope::Project,
                TimestampMs(1),
            )
            .await
            .unwrap();
        lh_core::SharedConfiguration::new(writer.configuration().clone())
    }

    async fn runner(&self, provider: StubProvider) -> SessionRunner {
        let tools = ToolRegistry::new();
        bootstrap::open_runner(
            &self.root,
            bootstrap::open_project_database(&self.root),
            &self.id,
            SessionCapabilities {
                provider: Arc::new(provider),
                reviewer: Arc::new(AllowAllReviewer),
                answerer: Arc::new(UnavailableAnswerer),
                asker: Arc::new(lh_core::UnavailableAsker),
                tools,
                extensions: None,
                events: Arc::new(NullEventSink),
                model: "stub".to_owned(),
                thinking: 0.0,
                configuration: self.allow_edits_configuration().await,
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

struct AllowAllReviewer;

#[async_trait::async_trait]
impl Reviewer for AllowAllReviewer {
    async fn review(&self, _request: &ReviewRequest<'_>) -> Result<Verdict, ReviewError> {
        Ok(Verdict::allow("stub reviewer"))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

enum Step {
    Text(String),
    Call {
        call_id: String,
        tool_name: String,
        arguments: String,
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
            Some(Step::Text(text)) => Ok(ModelResponse {
                text: Some(text),
                tool_calls: Vec::new(),
                usage: None,
                ..Default::default()
            }),
            Some(Step::Call {
                call_id,
                tool_name,
                arguments,
            }) => Ok(ModelResponse {
                text: None,
                tool_calls: vec![ToolCall {
                    call_id,
                    tool_name,
                    arguments,
                }],
                usage: None,
                ..Default::default()
            }),
            None => Err(ProviderError::new("script exhausted")),
        }
    }
}

fn clock(start: i64) -> impl FnMut() -> TimestampMs {
    let mut next = start;
    move || {
        next += 1;
        TimestampMs(next)
    }
}

fn bash_call(call_id: &str, command: &str) -> Step {
    Step::Call {
        call_id: call_id.into(),
        tool_name: "bash".into(),
        arguments: serde_json::json!({ "command": command }).to_string(),
    }
}

async fn entries(fixture: &Fixture) -> Vec<MessageEntry> {
    fixture
        .entries()
        .await
        .entries_after(None, 100.try_into().unwrap())
        .await
        .unwrap()
}

async fn tool_results(fixture: &Fixture) -> Vec<(EntryOrdinal, ToolResult)> {
    entries(fixture)
        .await
        .into_iter()
        .filter(|entry| entry.kind == EntryKind::ToolResult)
        .map(|entry| (entry.ordinal, payload_tool_result(&entry.payload).unwrap()))
        .collect()
}

async fn tool_call_ordinals(fixture: &Fixture) -> Vec<EntryOrdinal> {
    entries(fixture)
        .await
        .into_iter()
        .filter(|entry| entry.kind == EntryKind::ToolCall)
        .map(|entry| entry.ordinal)
        .collect()
}

#[tokio::test]
async fn a_completed_command_claims_unknown_effects_and_exchanges_call_ids() {
    let fixture = Fixture::new();
    let command = if cfg!(windows) {
        "[Console]::Write(\"hello`n\")"
    } else {
        "echo hello"
    };
    let stub = StubProvider::scripted(vec![
        bash_call("call-1", command),
        Step::Text("done".into()),
    ]);
    let runner = fixture.runner(stub.clone()).await;
    runner.submit("run it", TimestampMs(10)).await.unwrap();
    let completed = runner.run_turns(&mut clock(20)).await.unwrap();
    assert_eq!(completed.len(), 1);
    let results = tool_results(&fixture).await;
    assert_eq!(results.len(), 1);
    let (_, result) = &results[0];
    assert_eq!(result.call_id, "call-1");
    assert_eq!(result.operation, command);
    assert_eq!(result.execution_outcome, ExecutionOutcome::Completed);
    assert_eq!(result.effect_outcome, EffectOutcome::Unknown);
    assert_eq!(result.exit_code, Some(0));
    assert_eq!(result.bounded_output.as_deref(), Some("hello\n"));
    assert_eq!(result.omission, None);
    assert_eq!(result.output_file, None);
    let requests = stub.requests();
    assert_eq!(
        requests[1].messages,
        vec![
            ModelMessage::User {
                text: "run it".into()
            },
            ModelMessage::AssistantToolCall {
                call: ToolCall {
                    call_id: "call-1".into(),
                    tool_name: "bash".into(),
                    arguments: serde_json::json!({ "command": command }).to_string(),
                }
            },
            ModelMessage::ToolResult {
                call_id: "call-1".into(),
                text: render_tool_result(result),
                images: Vec::new(),
            },
        ]
    );
    assert!(
        render_tool_result(result).starts_with(&format!("{command}: exit 0")),
        "the rendered header must not carry the tool name"
    );
}

#[tokio::test]
async fn line_overflow_spools_the_complete_output_retrievably() {
    let fixture = Fixture::new();
    let command = if cfg!(windows) {
        "1..3000 | ForEach-Object { [Console]::Write(\"$_`n\") }"
    } else {
        "seq 1 3000"
    };
    let stub = StubProvider::scripted(vec![
        bash_call("call-1", command),
        Step::Text("done".into()),
    ]);
    let runner = fixture.runner(stub.clone()).await;
    runner.submit("run it", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    let (_, result) = &tool_results(&fixture).await[0];
    let omission = result.omission.as_ref().unwrap();
    assert_eq!(omission.reached_limit, ReachedLimit::Lines);
    assert_eq!(omission.omitted_lines, 1000);
    assert!(!omission.first_line_partial);
    let output_file = result.output_file.as_ref().unwrap();
    assert_eq!(
        output_file.path,
        format!(
            ".agents/sessions/{}/bash-{}.log",
            fixture.id.as_str(),
            tool_call_ordinals(&fixture).await[0].0
        )
    );
    let spooled = fs::read(fixture.root.join(&output_file.path)).unwrap();
    assert_eq!(spooled.len(), 13893);
    let text = String::from_utf8(spooled).unwrap();
    assert!(text.starts_with("1\n"));
    assert!(text.ends_with("3000\n"));
    assert_eq!(text.lines().count(), 3000);
    let bounded = result.bounded_output.as_ref().unwrap();
    assert!(bounded.starts_with("1001\n"));
    assert!(bounded.ends_with("3000\n"));
    let rendered = render_tool_result(result);
    assert!(rendered.contains("1000 lines omitted at the line limit."));
    assert!(rendered.contains(&format!("Full output: {}", output_file.path)));
}

#[tokio::test]
async fn byte_overflow_with_a_giant_line_serves_an_explicit_partial_tail() {
    let fixture = Fixture::new();
    let command = if cfg!(windows) {
        "[Console]::Write(('a' * 200000))"
    } else {
        "head -c 200000 /dev/zero | tr '\\0' 'a'"
    };
    let stub = StubProvider::scripted(vec![
        bash_call("call-1", command),
        Step::Text("done".into()),
    ]);
    let runner = fixture.runner(stub.clone()).await;
    runner.submit("run it", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    let (_, result) = &tool_results(&fixture).await[0];
    let omission = result.omission.as_ref().unwrap();
    assert_eq!(omission.reached_limit, ReachedLimit::Bytes);
    assert_eq!(omission.omitted_lines, 1);
    assert_eq!(omission.omitted_bytes, 148800);
    assert!(omission.first_line_partial);
    let bounded = result.bounded_output.as_ref().unwrap();
    assert_eq!(bounded.len(), 51200);
    assert!(bounded.bytes().all(|byte| byte == b'a'));
    let output_file = result.output_file.as_ref().unwrap();
    let spooled = fs::read(fixture.root.join(&output_file.path)).unwrap();
    assert_eq!(spooled.len(), 200000);
    assert!(spooled.iter().all(|&byte| byte == b'a'));
    let rendered = render_tool_result(result);
    assert!(rendered.contains("The first line shown is only the tail of a longer line."));
}

#[tokio::test]
async fn non_utf8_output_is_served_lossily_and_spooled_exactly() {
    let fixture = Fixture::new();
    let small_cmd = if cfg!(windows) {
        "[Console]::OpenStandardOutput().Write([byte[]]@(111,107,255,10), 0, 4)"
    } else {
        "printf 'ok\\377\\n'"
    };
    let large_cmd = if cfg!(windows) {
        "$b = [byte[]]::new(100000); [array]::Fill($b, [byte]255); [Console]::OpenStandardOutput().Write($b, 0, $b.Length)"
    } else {
        "head -c 100000 /dev/zero | LC_ALL=C tr '\\0' '\\377'"
    };
    let stub = StubProvider::scripted(vec![
        Step::Call {
            call_id: "call-1".into(),
            tool_name: "bash".into(),
            arguments: serde_json::json!({ "command": small_cmd }).to_string(),
        },
        Step::Call {
            call_id: "call-2".into(),
            tool_name: "bash".into(),
            arguments: serde_json::json!({ "command": large_cmd }).to_string(),
        },
        Step::Text("done".into()),
    ]);
    let runner = fixture.runner(stub.clone()).await;
    runner.submit("run it", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    let results = tool_results(&fixture).await;
    assert_eq!(results.len(), 2);
    let (_, small) = &results[0];
    assert_eq!(small.call_id, "call-1");
    assert_eq!(small.bounded_output.as_deref(), Some("ok\u{FFFD}\n"));
    assert_eq!(small.output_file, None);
    let (_, large) = &results[1];
    assert_eq!(large.call_id, "call-2");
    let bounded = large.bounded_output.as_ref().unwrap();
    assert_eq!(bounded.chars().count(), 51200);
    assert!(bounded.chars().all(|character| character == '\u{FFFD}'));
    let omission = large.omission.as_ref().unwrap();
    assert!(omission.first_line_partial);
    let output_file = large.output_file.as_ref().unwrap();
    let spooled = fs::read(fixture.root.join(&output_file.path)).unwrap();
    assert_eq!(spooled.len(), 100000);
    assert!(spooled.iter().all(|&byte| byte == 0xFF));
}

#[tokio::test]
async fn stdin_is_closed_so_a_reading_command_exits() {
    let fixture = Fixture::new();
    let command = if cfg!(windows) {
        "[Console]::In.ReadToEnd() | Out-Null"
    } else {
        "cat"
    };
    let stub = StubProvider::scripted(vec![bash_call("call-1", command), Step::Text("done".into())]);
    let runner = fixture.runner(stub.clone()).await;
    runner.submit("run it", TimestampMs(10)).await.unwrap();
    let started = std::time::Instant::now();
    runner.run_turns(&mut clock(20)).await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(30));
    let (_, result) = &tool_results(&fixture).await[0];
    assert_eq!(result.execution_outcome, ExecutionOutcome::Completed);
    assert_eq!(result.exit_code, Some(0));
    assert_eq!(result.bounded_output, None);
}

#[tokio::test]
async fn a_timeout_kills_the_command_and_its_descendants() {
    let fixture = Fixture::new();
    let command = if cfg!(windows) {
        "$p = Start-Process pwsh -ArgumentList '-NoLogo','-NoProfile','-NonInteractive','-Command','Start-Sleep 30' -PassThru -WindowStyle Hidden; Write-Output $p.Id; Start-Sleep 30"
    } else {
        "sleep 30 & echo $!; sleep 30"
    };
    let stub = StubProvider::scripted(vec![
        Step::Call {
            call_id: "call-1".into(),
            tool_name: "bash".into(),
            arguments: serde_json::json!({
                "command": command,
                "timeout": 2
            })
            .to_string(),
        },
        Step::Text("done".into()),
    ]);
    let runner = fixture.runner(stub.clone()).await;
    runner.submit("run it", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    let (_, result) = &tool_results(&fixture).await[0];
    assert_eq!(result.execution_outcome, ExecutionOutcome::Failed);
    assert_eq!(result.effect_outcome, EffectOutcome::Possible);
    assert_eq!(
        result.termination,
        Some(Termination::TimedOut { seconds: 2 })
    );
    assert_eq!(result.exit_code, None);
    let bounded = result.bounded_output.as_ref().unwrap();
    let grandchild: i32 = bounded.trim().parse().unwrap();
    assert!(grandchild > 0);
    assert_dead(grandchild);
}

#[tokio::test]
async fn an_interrupt_through_the_runner_kills_descendants_and_leaves_an_incomplete_turn() {
    let fixture = Fixture::new();
    let ready = fixture.root.join("interrupt-grandchild-ready");
    let ready_path = ready.display().to_string();
    let command = if cfg!(windows) {
        format!(
            "$p = Start-Process pwsh -ArgumentList '-NoLogo','-NoProfile','-NonInteractive','-Command','Start-Sleep 30' -PassThru -WindowStyle Hidden; Write-Output $p.Id; [System.IO.File]::WriteAllText('{}', '1'); Start-Sleep 30",
            ready_path.replace('\'', "''")
        )
    } else {
        format!(
            "sleep 30 & echo $!; printf '1' > '{}'; sleep 30",
            ready_path.replace('\'', "'\\''")
        )
    };
    let stub = StubProvider::scripted(vec![bash_call("call-1", &command)]);
    let runner = fixture.runner(stub.clone()).await;
    let interrupt = runner.interrupt();
    runner.submit("run it", TimestampMs(10)).await.unwrap();
    let waiter_ready = ready.clone();
    std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < deadline && !waiter_ready.exists() {
            std::thread::sleep(Duration::from_millis(15));
        }
        std::thread::sleep(Duration::from_millis(100));
        interrupt.request();
    });
    let error = runner.run_turns(&mut clock(20)).await.unwrap_err();
    assert!(matches!(error, TurnLoopError::Interrupted));
    let results = tool_results(&fixture).await;
    assert_eq!(results.len(), 1);
    let (_, result) = &results[0];
    assert_eq!(result.execution_outcome, ExecutionOutcome::Failed);
    assert_eq!(result.effect_outcome, EffectOutcome::Possible);
    assert_eq!(result.termination, Some(Termination::Interrupted));
    let grandchild: i32 = result
        .bounded_output
        .as_ref()
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert_dead(grandchild);
    let kinds: Vec<EntryKind> = entries(&fixture)
        .await
        .into_iter()
        .map(|entry| entry.kind)
        .collect();
    assert_eq!(
        kinds,
        [
            EntryKind::UserMessage,
            EntryKind::ToolCall,
            EntryKind::ToolResult,
        ],
        "an interrupted turn records its user message, call and result with no assistant reply or turn boundary"
    );

    drop(runner);
    let stub = StubProvider::scripted(vec![Step::Text("resumed".into())]);
    let runner = fixture.runner(stub.clone()).await;
    runner.submit("continue", TimestampMs(50)).await.unwrap();
    let completed = runner.run_turns(&mut clock(60)).await.unwrap();
    assert_eq!(completed.len(), 1);
    let messages = &stub.requests()[0].messages;
    let described: Vec<String> = messages
        .iter()
        .map(|message| match message {
            ModelMessage::User { text } => format!("user: {text}"),
            ModelMessage::Assistant { text } => format!("assistant: {text}"),
            ModelMessage::AssistantReasoning { .. } => "reasoning".to_owned(),
            ModelMessage::AssistantToolCall { call } => {
                format!("call: {} {}", call.tool_name, call.call_id)
            }
            ModelMessage::ToolResult { call_id, text, .. } => format!("result: {call_id} {text}"),
        })
        .collect();
    assert_eq!(described[0], "user: run it");
    assert_eq!(described[1], "call: bash call-1");
    assert!(described[2].starts_with("result: call-1"));
    assert_eq!(described[3], "user: continue");
    assert_eq!(described.len(), 4);
}

#[tokio::test]
async fn unknown_tools_and_invalid_arguments_are_rejected_without_running() {
    let fixture = Fixture::new();
    let stub = StubProvider::scripted(vec![
        Step::Call {
            call_id: "call-1".into(),
            tool_name: "nonexistent".into(),
            arguments: serde_json::json!({ "command": "echo hi" }).to_string(),
        },
        Step::Call {
            call_id: "call-2".into(),
            tool_name: "bash".into(),
            arguments: "not json".into(),
        },
        Step::Call {
            call_id: "call-3".into(),
            tool_name: "bash".into(),
            arguments: serde_json::json!({ "command": "" }).to_string(),
        },
        Step::Text("done".into()),
    ]);
    let runner = fixture.runner(stub.clone()).await;
    runner.submit("run it", TimestampMs(10)).await.unwrap();
    let completed = runner.run_turns(&mut clock(20)).await.unwrap();
    assert_eq!(completed.len(), 1);
    let results = tool_results(&fixture).await;
    assert_eq!(results.len(), 3);
    for (index, (_, result)) in results.iter().enumerate() {
        assert_eq!(result.execution_outcome, ExecutionOutcome::Rejected);
        assert_eq!(result.effect_outcome, EffectOutcome::None);
        assert_eq!(result.exit_code, None);
        assert_eq!(result.omission, None);
        assert_eq!(result.output_file, None);
        assert_eq!(
            result.bounded_output.as_deref(),
            Some(match index {
                0 => "unknown tool nonexistent",
                1 => "arguments must be a JSON object",
                2 => "command must be a non-empty string",
                _ => unreachable!(),
            })
        );
    }
    let user_root = fixture.root.join("rejected-marker.txt");
    assert!(!user_root.exists());
}

#[tokio::test]
async fn input_claimed_at_a_step_boundary_joins_the_running_turn() {
    let fixture = Fixture::new();
    let command = if cfg!(windows) {
        "Start-Sleep 1; Write-Output done"
    } else {
        "sleep 1; echo done"
    };
    let stub = StubProvider::scripted(vec![
        bash_call("call-1", command),
        Step::Text("finished".into()),
    ]);
    let runner = fixture.runner(stub.clone()).await;
    runner.submit("start", TimestampMs(10)).await.unwrap();
    let submitter = runner.submit_handle();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        submitter.submit("steering", TimestampMs(30)).await.unwrap();
    });
    let completed = runner.run_turns(&mut clock(40)).await.unwrap();
    assert_eq!(completed.len(), 1);
    let texts: Vec<String> = completed[0]
        .user_entries
        .iter()
        .map(|entry| payload_text(&entry.payload).unwrap().to_owned())
        .collect();
    assert_eq!(texts, ["start", "steering"]);
    let messages = &stub.requests()[1].messages;
    assert!(matches!(
        &messages[messages.len() - 2],
        ModelMessage::ToolResult { call_id, text, .. }
            if call_id == "call-1" && text.starts_with(command)
    ));
    assert_eq!(
        messages[messages.len() - 1],
        ModelMessage::User {
            text: "steering".into()
        }
    );
}

fn assert_dead(pid: i32) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if !lh_core::testing::tools::check_process_alive(pid as u32) {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("process {pid} is still alive");
}

#[test]
fn pwsh_startup_probe_requires_powershell_seven_with_install_guidance() {
    use lh_core::testing::tools::{PwshProbeResult, evaluate_pwsh_probe, parse_pwsh_major_output};

    assert!(evaluate_pwsh_probe(PwshProbeResult::Found { major_version: 7 }).is_ok());
    assert_eq!(parse_pwsh_major_output("7\r\n"), Some(7));

    let missing = evaluate_pwsh_probe(PwshProbeResult::Missing).unwrap_err();
    assert!(missing.message().contains("PowerShell 7+ (pwsh)"));
    assert!(missing.message().contains("https://aka.ms/powershell"));

    let legacy = evaluate_pwsh_probe(PwshProbeResult::Found { major_version: 5 }).unwrap_err();
    assert!(legacy.message().contains("PowerShell 5"));
    assert!(legacy.message().contains("PowerShell 7+"));

    let failed = evaluate_pwsh_probe(PwshProbeResult::Failed {
        detail: "spawn error".to_owned(),
    })
    .unwrap_err();
    assert!(failed.message().contains("spawn error"));

    let unreadable = evaluate_pwsh_probe(PwshProbeResult::Unreadable {
        output: "oops".to_owned(),
    })
    .unwrap_err();
    assert!(unreadable.message().contains("oops"));
}
