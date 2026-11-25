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

use lh_core::{
    NullEventSink, TaskDisposition, TaskState,
    bootstrap,
    testing::entry_tree::{EntryKind, EntryTree, MessageEntry},
    testing::project_state::{ensure_state_tree, sessions_directory},
    testing::provider::{ModelMessage, ModelRequest, ModelResponse, Provider, ProviderError, ToolCall},
    testing::session::turn_loop::{SessionCapabilities, SessionRunner},
    testing::store::{SessionId, TimestampMs},
    testing::tools::{ExecutionOutcome, ReviewError, ReviewRequest, Reviewer, ToolRegistry, ToolResult, UnavailableAnswerer, Verdict, payload_tool_result},
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    root: PathBuf,
    id: SessionId,
}

impl Fixture {
    fn new() -> Self {
        let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let serial = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("lh-tasks-{}-{time}-{serial}", std::process::id()));
        fs::create_dir(&root).unwrap();
        ensure_state_tree(&root).unwrap();
        Self { root, id: SessionId::new("tasks").unwrap() }
    }

    async fn configuration(&self, writes: &[(&str, &str)]) -> lh_core::SharedConfiguration {
        let home = self.root.join("home");
        fs::create_dir_all(&home).unwrap();
        let mut writer = bootstrap::open_configuration_writer(
            bootstrap::open_project_database(&self.root),
            bootstrap::open_user_database(&home),
            Vec::new(),
        )
        .await
        .unwrap();
        writer.set("approval.mode", "allow_edits", lh_core::WriteScope::Project, TimestampMs(1)).await.unwrap();
        for (key, value) in writes {
            writer.set(key, value, lh_core::WriteScope::Project, TimestampMs(1)).await.unwrap();
        }
        lh_core::SharedConfiguration::new(writer.configuration().clone())
    }

    async fn runner(&self, provider: StubProvider, writes: &[(&str, &str)]) -> SessionRunner {
        bootstrap::open_runner(
            &self.root,
            bootstrap::open_project_database(&self.root),
            &self.id,
            SessionCapabilities {
                provider: Arc::new(provider),
                reviewer: Arc::new(AllowAllReviewer),
                answerer: Arc::new(UnavailableAnswerer),
                asker: Arc::new(lh_core::UnavailableAsker),
                tools: ToolRegistry::new(),
                extensions: None,
                events: Arc::new(NullEventSink),
                model: "stub".to_owned(),
                thinking: 0.0,
                configuration: self.configuration(writes).await,
                catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&self.root.join("absent-catalog"))),
                apply_provider: None,
                apply_model: None,
                provider_factory: None,
            },
            TimestampMs(1),
        )
        .await
        .unwrap()
    }

    async fn entries(&self) -> Vec<MessageEntry> {
        let database = bootstrap::open_session(&sessions_directory(&self.root), &self.id, TimestampMs(0)).await.unwrap();
        EntryTree::new(&database).entries_after(None, 200.try_into().unwrap()).await.unwrap()
    }

    async fn task_store(&self) -> lh_core::testing::background_tasks::TaskStore {
        let database = bootstrap::open_session(&sessions_directory(&self.root), &self.id, TimestampMs(0)).await.unwrap();
        lh_core::testing::background_tasks::TaskStore::new(&database)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct AllowAllReviewer;

#[async_trait::async_trait]
impl Reviewer for AllowAllReviewer {
    async fn review(&self, _request: &ReviewRequest<'_>) -> Result<Verdict, ReviewError> {
        Ok(Verdict::allow("stub reviewer"))
    }
}

enum Step {
    Text(String),
    Call { call_id: String, arguments: String },
}

#[derive(Clone)]
struct StubProvider {
    state: Arc<Mutex<StubState>>,
}

struct StubState {
    script: VecDeque<Step>,
    requests: Vec<ModelRequest>,
}

impl StubProvider {
    fn scripted(steps: Vec<Step>) -> Self {
        Self { state: Arc::new(Mutex::new(StubState { script: steps.into(), requests: Vec::new() })) }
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
            Some(Step::Text(text)) => Ok(ModelResponse { text: Some(text), tool_calls: Vec::new(), usage: None, ..Default::default() }),
            Some(Step::Call { call_id, arguments }) => Ok(ModelResponse {
                text: None,
                tool_calls: vec![ToolCall { call_id, tool_name: "bash".into(), arguments }],
                usage: None,
                ..Default::default()
            }),
            None => Err(ProviderError::new("script exhausted")),
        }
    }
}

fn clock(start: i64) -> impl FnMut() -> TimestampMs {
    let mut next = start;
    move || { next += 1; TimestampMs(next) }
}

fn bash_call(call_id: &str, arguments: serde_json::Value) -> Step {
    Step::Call { call_id: call_id.into(), arguments: arguments.to_string() }
}

async fn tool_results(fixture: &Fixture) -> Vec<ToolResult> {
    fixture.entries().await.into_iter()
        .filter(|entry| entry.kind == EntryKind::ToolResult)
        .map(|entry| payload_tool_result(&entry.payload).unwrap())
        .collect()
}

#[tokio::test]
async fn a_background_task_returns_running_and_notifies_on_completion() {
    let fixture = Fixture::new();
    let command = if cfg!(windows) {
        "Write-Output hello; Start-Sleep -Milliseconds 200"
    } else {
        "echo hello; sleep 0.2"
    };
    let stub = StubProvider::scripted(vec![
        bash_call("call-1", serde_json::json!({"command": command, "disposition": "background"})),
        Step::Text("done".into()),
        Step::Text("acknowledged".into()),
    ]);
    let runner = fixture.runner(stub.clone(), &[]).await;
    runner.submit("run it", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();

    let results = tool_results(&fixture).await;
    assert_eq!(results[0].execution_outcome, ExecutionOutcome::Running);
    let report = results[0].task.as_ref().expect("a background result carries a task report");
    assert_eq!(report.state, TaskState::Running);
    assert_eq!(report.disposition, TaskDisposition::Background);
    let task_id = report.task_id.clone();
    let output_file = results[0].output_file.as_ref().expect("the spool path is returned");
    assert!(fixture.root.join(&output_file.path).exists());

    let store = fixture.task_store().await;
    let deadline = SystemTime::now() + Duration::from_secs(10);
    let mut state = TaskState::Running;
    while SystemTime::now() < deadline {
        state = store.task(&task_id).await.unwrap().unwrap().state;
        if state == TaskState::Completed { break; }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(state, TaskState::Completed);
    assert_eq!(store.task(&task_id).await.unwrap().unwrap().exit_code, Some(0));

    assert!(runner.has_pending_input().await, "completion admits a notification");
    runner.run_turns(&mut clock(40)).await.unwrap();
    let requests = stub.requests();
    let last = requests.last().unwrap();
    let notification = last.messages.iter().find_map(|message| match message {
        ModelMessage::User { text } if text.contains("Background task") && text.contains("completed (exit 0)") => Some(text.clone()),
        _ => None,
    }).expect("the next request carries the completion notification");
    assert!(notification.contains("hello"));
    assert!(notification.contains(&output_file.path));
}

#[tokio::test]
async fn a_cursor_read_serves_incremental_output_and_the_spool_holds_everything() {
    let fixture = Fixture::new();
    let command = if cfg!(windows) {
        "1..100 | ForEach-Object { [Console]::Write(\"$_`n\") }; Start-Sleep -Milliseconds 300"
    } else {
        "seq 1 100; sleep 0.3"
    };
    let stub = StubProvider::scripted(vec![
        bash_call("call-1", serde_json::json!({"command": command, "disposition": "background"})),
        Step::Text("done".into()),
    ]);
    let runner = fixture.runner(stub, &[]).await;
    runner.submit("run it", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    let task_id = tool_results(&fixture).await[0].task.as_ref().unwrap().task_id.clone();

    let store = fixture.task_store().await;
    let deadline = SystemTime::now() + Duration::from_secs(10);
    while SystemTime::now() < deadline {
        if store.task(&task_id).await.unwrap().unwrap().state == TaskState::Completed { break; }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let first = runner.task_output(&task_id, 0).await.unwrap();
    let first_text = first.output.unwrap();
    assert!(first_text.starts_with("1\n"));
    assert!(first.next_cursor > 0);
    let second = runner.task_output(&task_id, first.next_cursor).await.unwrap();
    let mut whole = first_text;
    whole.push_str(&second.output.unwrap_or_default());
    assert!(whole.ends_with("100\n"));
    assert_eq!(whole.lines().count(), 100);

    let record = store.task(&task_id).await.unwrap().unwrap();
    let spooled = fs::read_to_string(fixture.root.join(record.output_path.unwrap())).unwrap();
    assert_eq!(spooled, whole);
}

#[tokio::test]
async fn a_monitor_is_shown_by_description_and_notifies_when_its_stream_ends() {
    let fixture = Fixture::new();
    let command = if cfg!(windows) {
        "Start-Sleep -Milliseconds 200; Write-Output bye"
    } else {
        "sleep 0.2; echo bye"
    };
    let stub = StubProvider::scripted(vec![
        bash_call("call-1", serde_json::json!({"command": command, "disposition": "monitor", "description": "dev server"})),
        Step::Text("done".into()),
        Step::Text("ack".into()),
    ]);
    let runner = fixture.runner(stub.clone(), &[]).await;
    runner.submit("watch", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    let report = tool_results(&fixture).await[0].task.as_ref().unwrap().clone();
    assert_eq!(report.disposition, TaskDisposition::Monitor);
    let task_id = report.task_id.clone();

    let store = fixture.task_store().await;
    let deadline = SystemTime::now() + Duration::from_secs(10);
    while SystemTime::now() < deadline {
        if store.task(&task_id).await.unwrap().unwrap().state == TaskState::Completed { break; }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(runner.has_pending_input().await);
    runner.run_turns(&mut clock(40)).await.unwrap();
    let requests = stub.requests();
    let notification = requests.last().unwrap().messages.iter().find_map(|message| match message {
        ModelMessage::User { text } if text.starts_with("Monitor ") => Some(text.clone()),
        _ => None,
    }).expect("a monitor completion uses the monitor marker");
    assert!(notification.contains("dev server"));
}

#[tokio::test]
async fn ctrl_b_detaches_the_running_foreground_command_without_restarting_it() {
    let fixture = Fixture::new();
    let command = if cfg!(windows) {
        "Start-Sleep -Milliseconds 1500; Write-Output done"
    } else {
        "sleep 0.6; echo done"
    };
    let stub = StubProvider::scripted(vec![
        bash_call("call-1", serde_json::json!({"command": command})),
        Step::Text("finished".into()),
        Step::Text("ack".into()),
    ]);
    let runner = Arc::new(fixture.runner(stub.clone(), &[]).await);
    runner.submit("run it", TimestampMs(10)).await.unwrap();
    let turn_runner = Arc::clone(&runner);
    let turn = tokio::spawn(async move {
        turn_runner.run_turns(&mut clock(20)).await
    });
    let detach_deadline = SystemTime::now() + Duration::from_secs(5);
    let mut detached = false;
    while SystemTime::now() < detach_deadline {
        if runner.background_foreground_command() {
            detached = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    assert!(detached, "a running foreground command detaches");
    turn.await.unwrap().unwrap();

    let results = tool_results(&fixture).await;
    assert_eq!(results[0].execution_outcome, ExecutionOutcome::Running);
    let report = results[0].task.as_ref().unwrap();
    assert_eq!(report.disposition, TaskDisposition::Background);
    let task_id = report.task_id.clone();
    let store = fixture.task_store().await;
    let deadline = SystemTime::now() + Duration::from_secs(10);
    let mut state = TaskState::Running;
    while SystemTime::now() < deadline {
        state = store.task(&task_id).await.unwrap().unwrap().state;
        if state == TaskState::Completed { break; }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(state, TaskState::Completed);
    assert!(runner.has_pending_input().await);
}

#[tokio::test]
async fn an_interrupt_terminates_background_tasks_and_leaves_readable_records() {
    let fixture = Fixture::new();
    let command = if cfg!(windows) {
        "$p = Start-Process pwsh -ArgumentList '-NoLogo','-NoProfile','-NonInteractive','-Command','Start-Sleep 30' -PassThru -WindowStyle Hidden; Write-Output $p.Id; Start-Sleep 30"
    } else {
        "sleep 30 & echo $!; sleep 30"
    };
    let stub = StubProvider::scripted(vec![
        bash_call("call-1", serde_json::json!({"command": command, "disposition": "background"})),
        Step::Text("done".into()),
    ]);
    let runner = fixture.runner(stub, &[]).await;
    runner.submit("run it", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    let payload = tool_results(&fixture).await.remove(0);
    let task_id = payload.task.unwrap().task_id;
    let spool_path = payload.output_file.unwrap().path;
    let spool_file = fixture.root.join(&spool_path);
    let spool_deadline = SystemTime::now() + Duration::from_secs(5);
    let mut spooled = String::new();
    while SystemTime::now() < spool_deadline {
        spooled = fs::read_to_string(&spool_file).unwrap_or_default();
        if spooled.contains('\n') {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let grandchild: i32 = spooled.lines().next().unwrap_or("0").trim().parse().unwrap_or(0);

    runner.interrupt().request();
    let store = fixture.task_store().await;
    let deadline = SystemTime::now() + Duration::from_secs(10);
    let mut state = TaskState::Running;
    while SystemTime::now() < deadline {
        state = store.task(&task_id).await.unwrap().unwrap().state;
        if state == TaskState::Interrupted { break; }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(state, TaskState::Interrupted, "the interrupted background task records interrupted");
    assert!(store.active().await.unwrap().is_empty());
    if grandchild > 0 {
        assert_dead(grandchild);
    }
    let record = store.task(&task_id).await.unwrap().unwrap();
    assert_eq!(record.state, TaskState::Interrupted, "the record stays readable after interrupt");
}

fn assert_dead(pid: i32) {
    let deadline = SystemTime::now() + Duration::from_secs(10);
    while SystemTime::now() < deadline {
        if !lh_core::testing::tools::check_process_alive(pid as u32) {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("process {pid} is still alive");
}

#[tokio::test]
async fn the_cap_queues_excess_starts_in_admission_order() {
    let fixture = Fixture::new();
    let sleep_cmd = if cfg!(windows) {
        "Start-Sleep -Milliseconds 600"
    } else {
        "sleep 0.4"
    };
    let stub = StubProvider::scripted(vec![
        bash_call("call-1", serde_json::json!({"command": sleep_cmd, "disposition": "background"})),
        bash_call("call-2", serde_json::json!({"command": sleep_cmd, "disposition": "background"})),
        Step::Text("done".into()),
    ]);
    let runner = fixture.runner(stub, &[("bash.background.max_concurrent", "1")]).await;
    runner.submit("run them", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    let results = tool_results(&fixture).await;
    let first = results[0].task.as_ref().unwrap();
    let second = results[1].task.as_ref().unwrap();
    assert_eq!(first.state, TaskState::Running);
    assert_eq!(second.state, TaskState::Queued);

    let store = fixture.task_store().await;
    let deadline = SystemTime::now() + Duration::from_secs(15);
    let mut both_done = false;
    while SystemTime::now() < deadline {
        let a = store.task(&first.task_id).await.unwrap().unwrap().state;
        let b = store.task(&second.task_id).await.unwrap().unwrap().state;
        if a == TaskState::Completed && b == TaskState::Completed { both_done = true; break; }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(both_done, "the queued task starts when a slot frees and both complete");
}

#[tokio::test]
async fn the_watchdog_notifies_on_a_prompt_like_stalled_tail_only() {
    let fixture = Fixture::new();
    let prompt_cmd = if cfg!(windows) {
        "[Console]::Write('Install? (y/n)'); Start-Sleep 4"
    } else {
        "printf 'Install? (y/n)'; sleep 3"
    };
    let slow_cmd = if cfg!(windows) {
        "Start-Sleep 4"
    } else {
        "sleep 3"
    };
    let stub = StubProvider::scripted(vec![
        bash_call("call-1", serde_json::json!({"command": prompt_cmd, "disposition": "background"})),
        bash_call("call-2", serde_json::json!({"command": slow_cmd, "disposition": "background"})),
        Step::Text("done".into()),
    ]);
    let runner = fixture.runner(stub, &[("bash.background.stall_seconds", "1")]).await;
    runner.submit("run them", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    let results = tool_results(&fixture).await;
    let prompt_task = results[0].task.as_ref().unwrap().task_id.clone();
    let slow_task = results[1].task.as_ref().unwrap().task_id.clone();

    let store = fixture.task_store().await;
    let deadline = SystemTime::now() + Duration::from_secs(8);
    let mut notified = false;
    while SystemTime::now() < deadline {
        if store.task(&prompt_task).await.unwrap().unwrap().stall_notified { notified = true; break; }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(notified, "the prompt-like stalled task earns a stall notice");
    assert!(!store.task(&slow_task).await.unwrap().unwrap().stall_notified, "a slow non-prompt task stays silent");
    assert!(runner.has_pending_input().await);
    runner.interrupt().request();
}

#[tokio::test]
async fn a_monitor_is_exempt_from_stall_notices() {
    let fixture = Fixture::new();
    let monitor_cmd = if cfg!(windows) {
        "[Console]::Write('Continue? (y/n)'); Start-Sleep 4"
    } else {
        "printf 'Continue? (y/n)'; sleep 3"
    };
    let stub = StubProvider::scripted(vec![
        bash_call("call-1", serde_json::json!({"command": monitor_cmd, "disposition": "monitor", "description": "watcher"})),
        Step::Text("done".into()),
    ]);
    let runner = fixture.runner(stub, &[("bash.background.stall_seconds", "1")]).await;
    runner.submit("watch", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    let task_id = tool_results(&fixture).await[0].task.as_ref().unwrap().task_id.clone();
    tokio::time::sleep(Duration::from_secs(2)).await;
    let store = fixture.task_store().await;
    assert!(!store.task(&task_id).await.unwrap().unwrap().stall_notified, "a monitor never earns a stall notice");
    runner.interrupt().request();
}

#[tokio::test]
async fn a_fresh_owner_reconciles_records_left_running_by_a_dead_process() {
    let fixture = Fixture::new();
    let sleep_cmd = if cfg!(windows) {
        "Start-Sleep 30"
    } else {
        "sleep 30"
    };
    let stub = StubProvider::scripted(vec![
        bash_call("call-1", serde_json::json!({"command": sleep_cmd, "disposition": "background"})),
        Step::Text("done".into()),
    ]);
    let runner = fixture.runner(stub, &[]).await;
    runner.submit("run it", TimestampMs(10)).await.unwrap();
    runner.run_turns(&mut clock(20)).await.unwrap();
    let task_id = tool_results(&fixture).await[0].task.as_ref().unwrap().task_id.clone();
    drop(runner);

    let stub = StubProvider::scripted(vec![Step::Text("resumed".into())]);
    let resumed = fixture.runner(stub, &[]).await;
    let _ = resumed;
    let store = fixture.task_store().await;
    let record = store.task(&task_id).await.unwrap().unwrap();
    assert_eq!(record.state, TaskState::Interrupted, "a dead owner's running task reconciles to interrupted");
}