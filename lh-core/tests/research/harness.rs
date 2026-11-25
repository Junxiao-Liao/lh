use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::{Value as Json, json};

use lh_core::{
    EventSink, ModelRequest, ModelResponse, Provider, ProviderError, SessionEvent, Tool,
    ToolCall, ToolCallContext, ToolRegistry, ToolResult, Usage, WriteScope, bootstrap,
    testing::{
        configuration::{ConfigurationWriter, SharedConfiguration},
        entry_tree::{EntryKind, EntryOrdinal, EntryTree, text_payload},
        project_state::{ensure_state_tree, sessions_directory},
        research::{ResearchLaunch, ResearchOutcome, ResearchRunRequest, run},
        store::{SessionDatabase, SessionId, TimestampMs},
        tools::{
            ApprovalGate, EditSnapshots, EffectOutcome, ExecutionLocation, ExecutionOutcome,
            FailClosedReviewer, FullReads, HostFileAccess, OutputRecorder, PathWriteLocks,
            ProjectGrantStore, ReadTool, UnavailableAnswerer,
        },
    },
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

pub fn now_ts() -> TimestampMs {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    TimestampMs(millis)
}

pub struct RecordingSink {
    pub events: Mutex<Vec<SessionEvent>>,
}

impl RecordingSink {
    pub fn new() -> Self {
        Self {
            events: Mutex::new(Vec::new()),
        }
    }
}

impl EventSink for RecordingSink {
    fn emit(&self, event: SessionEvent) {
        self.events.lock().unwrap().push(event);
    }
}

type ProviderHandler = Box<dyn Fn(usize, &ModelRequest) -> Result<ModelResponse, ProviderError> + Send + Sync>;

pub struct ScriptedProvider {
    calls: AtomicUsize,
    seen_prompts: Mutex<Vec<String>>,
    handler: ProviderHandler,
}

impl ScriptedProvider {
    pub fn new(
        handler: impl Fn(usize, &ModelRequest) -> Result<ModelResponse, ProviderError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            calls: AtomicUsize::new(0),
            seen_prompts: Mutex::new(Vec::new()),
            handler: Box::new(handler),
        }
    }

    pub fn call_count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    pub fn seen_prompts(&self) -> Vec<String> {
        self.seen_prompts.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl Provider for ScriptedProvider {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        let index = self.calls.fetch_add(1, Ordering::SeqCst);
        let summary = format!(
            "SYS: {}\nUSR: {}",
            request.system.first().map(String::as_str).unwrap_or(""),
            match request.messages.first() {
                Some(lh_core::ModelMessage::User { text }) => text.as_str(),
                _ => "",
            }
        );
        self.seen_prompts.lock().unwrap().push(summary);
        (self.handler)(index, request)
    }
}

pub fn response_with_tokens(text: &str, input: u64, output: u64) -> ModelResponse {
    ModelResponse {
        text: Some(text.to_owned()),
        tool_calls: Vec::new(),
        usage: Some(Usage {
            uncached_input: input,
            cache_read: 0,
            cache_write: 0,
            output,
            reasoning: None,
        }),
        ..ModelResponse::default()
    }
}

pub fn response_without_usage(text: &str) -> ModelResponse {
    ModelResponse {
        text: Some(text.to_owned()),
        tool_calls: Vec::new(),
        usage: None,
        ..ModelResponse::default()
    }
}

pub fn stage_of(request: &ModelRequest) -> &'static str {
    let sys = request.system.first().map(String::as_str).unwrap_or("");
    if sys.contains("research planner") {
        "plan"
    } else if sys.contains("read-only research scout") {
        "gather"
    } else if sys.contains("research reflector") {
        "reflect"
    } else if sys.contains("research synthesizer") {
        "synthesize"
    } else if sys.contains("attribution judge") {
        "verify"
    } else if sys.contains("repairing citation") {
        "repair"
    } else {
        "unknown"
    }
}

pub struct StubSearchTool {
    tool_name: String,
    calls: AtomicUsize,
    fail: bool,
    results: Json,
}

impl StubSearchTool {
    pub fn ok(name: &str, hits: Json) -> Self {
        Self {
            tool_name: name.to_owned(),
            calls: AtomicUsize::new(0),
            fail: false,
            results: json!({
                "scope": "web",
                "exhaustive": false,
                "results": hits
            }),
        }
    }

    pub fn failing(name: &str) -> Self {
        Self {
            tool_name: name.to_owned(),
            calls: AtomicUsize::new(0),
            fail: true,
            results: Json::Null,
        }
    }

    pub fn malformed(name: &str) -> Self {
        Self {
            tool_name: name.to_owned(),
            calls: AtomicUsize::new(0),
            fail: false,
            results: json!({"wrong_shape": true}),
        }
    }

    pub fn call_count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait::async_trait]
impl Tool for StubSearchTool {
    fn name(&self) -> &str {
        &self.tool_name
    }

    fn description(&self) -> &str {
        "Stub web search tool for tests"
    }

    fn input_schema(&self) -> Json {
        json!({
            "type": "object",
            "properties": {
                "query": { "type": "string" },
                "limit": { "type": "integer" },
                "scope": { "type": "string" }
            },
            "required": ["query"]
        })
    }

    async fn execute(&self, call: &ToolCall, _context: &ToolCallContext<'_>) -> ToolResult {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let outcome = if self.fail {
            ExecutionOutcome::Failed
        } else {
            ExecutionOutcome::Completed
        };
        let output = if self.fail {
            "search backend unreachable".to_owned()
        } else {
            self.results.to_string()
        };
        ToolResult {
            call_id: call.call_id.clone(),
            tool_name: self.tool_name.clone(),
            operation: call.arguments.clone(),
            execution_outcome: outcome,
            effect_outcome: EffectOutcome::None,
            execution_location: ExecutionLocation::Host,
            termination: None,
            exit_code: None,
            bounded_output: Some(output),
            omission: None,
            output_file: None,
            output_unavailable: false,
            served: None,
            files: None,
            edit_mode: None,
            image: None,
            task: None,
            child: None,
        }
    }
}

pub struct StubFetchTool {
    tool_name: String,
    pages: HashMap<String, (u16, String, String)>,
    call_counts: Mutex<HashMap<String, usize>>,
    delay_ms: u64,
}

impl StubFetchTool {
    pub fn new(name: &str, pages: Vec<(&str, u16, &str, &str)>) -> Self {
        let mut map = HashMap::new();
        for (url, status, title, text) in pages {
            map.insert(
                url.to_owned(),
                (status, title.to_owned(), text.to_owned()),
            );
        }
        Self {
            tool_name: name.to_owned(),
            pages: map,
            call_counts: Mutex::new(HashMap::new()),
            delay_ms: 0,
        }
    }

    pub fn with_delay_ms(mut self, delay_ms: u64) -> Self {
        self.delay_ms = delay_ms;
        self
    }

    pub fn count_for(&self, url_fragment: &str) -> usize {
        self.call_counts
            .lock()
            .unwrap()
            .iter()
            .filter(|(url, _)| url.contains(url_fragment))
            .map(|(_, count)| *count)
            .sum()
    }

    pub fn total_calls(&self) -> usize {
        self.call_counts.lock().unwrap().values().sum()
    }
}

#[async_trait::async_trait]
impl Tool for StubFetchTool {
    fn name(&self) -> &str {
        &self.tool_name
    }

    fn description(&self) -> &str {
        "Stub web fetch tool for tests"
    }

    fn input_schema(&self) -> Json {
        json!({
            "type": "object",
            "properties": {
                "url": { "type": "string" },
                "max_bytes": { "type": "integer" }
            },
            "required": ["url"]
        })
    }

    async fn execute(&self, call: &ToolCall, _context: &ToolCallContext<'_>) -> ToolResult {
        if self.delay_ms > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(self.delay_ms)).await;
        }
        let parsed: Json = serde_json::from_str(&call.arguments).unwrap_or(Json::Null);
        let url = parsed["url"].as_str().unwrap_or("").to_owned();
        *self
            .call_counts
            .lock()
            .unwrap()
            .entry(url.clone())
            .or_insert(0) += 1;

        let matched = self
            .pages
            .iter()
            .find(|(key, _)| url == **key || url.starts_with(key.as_str()));
        match matched {
            Some((_, (status, title, text))) => {
                let body = json!({
                    "final_url": url,
                    "status": status,
                    "content_type": "text/plain",
                    "complete": true,
                    "title": title,
                    "text": text
                });
                ToolResult {
                    call_id: call.call_id.clone(),
                    tool_name: self.tool_name.clone(),
                    operation: call.arguments.clone(),
                    execution_outcome: ExecutionOutcome::Completed,
                    effect_outcome: EffectOutcome::None,
                    execution_location: ExecutionLocation::Host,
                    termination: None,
                    exit_code: None,
                    bounded_output: Some(body.to_string()),
                    omission: None,
                    output_file: None,
                    output_unavailable: false,
                    served: None,
                    files: None,
                    edit_mode: None,
                    image: None,
                    task: None,
                    child: None,
                }
            }
            None => ToolResult {
                call_id: call.call_id.clone(),
                tool_name: self.tool_name.clone(),
                operation: call.arguments.clone(),
                execution_outcome: ExecutionOutcome::Failed,
                effect_outcome: EffectOutcome::None,
                execution_location: ExecutionLocation::Host,
                termination: None,
                exit_code: None,
                bounded_output: Some(format!("404 not found: {url}")),
                omission: None,
                output_file: None,
                output_unavailable: false,
                served: None,
                files: None,
                edit_mode: None,
                image: None,
                task: None,
                child: None,
            },
        }
    }
}

pub struct ResearchFixture {
    pub root: PathBuf,
    pub session_db: SessionDatabase,
    pub call_entry: EntryOrdinal,
    pub configuration: SharedConfiguration,
    pub writer: ConfigurationWriter,
    pub tools: ToolRegistry,
    pub events: Arc<RecordingSink>,
    pub project_grants: ProjectGrantStore,
}

impl ResearchFixture {
    pub async fn new() -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "lh-research-{}-{time}-{serial}",
            std::process::id()
        ));
        let root = base.join("project");
        let home = base.join("home");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&home).unwrap();
        ensure_state_tree(&root).unwrap();

        let project_db = bootstrap::open_project_database(&root);
        let user_db = bootstrap::open_user_database(&home);
        let project_grants = bootstrap::open_project_grants(project_db.clone());
        let writer = bootstrap::open_configuration_writer(project_db, user_db, Vec::new())
            .await
            .unwrap();
        let configuration = SharedConfiguration::new(writer.configuration().clone());

        let session_id = SessionId::new("parent-session").unwrap();
        let session_db = bootstrap::open_session(&sessions_directory(&root), &session_id, now_ts())
            .await
            .unwrap();
        let tree = EntryTree::new(&session_db);
        let call_entry = tree
            .append(
                EntryKind::UserMessage,
                &text_payload("start research").unwrap(),
                now_ts(),
            )
            .await
            .unwrap()
            .ordinal;

        let mut tools = ToolRegistry::new();
        tools.register(Arc::new(ReadTool::new(
            &root,
            session_id.as_str(),
            configuration.clone(),
            FullReads::new(),
            EditSnapshots::new(),
            Arc::new(HostFileAccess),
        )));
        let _locks = PathWriteLocks::new();

        Self {
            root,
            session_db,
            call_entry,
            configuration,
            writer,
            tools,
            events: Arc::new(RecordingSink::new()),
            project_grants,
        }
    }

    pub fn register_tool(&mut self, tool: Arc<dyn Tool>) {
        self.tools.register(tool);
    }

    pub async fn set_config(&mut self, key: &str, value: &str) {
        self.writer
            .set(key, value, WriteScope::Project, now_ts())
            .await
            .unwrap();
        self.configuration
            .replace(self.writer.configuration().clone());
    }

    pub async fn run_research(
        &self,
        provider: Arc<dyn Provider>,
        launch: ResearchLaunch,
        interrupt: Arc<AtomicBool>,
    ) -> Result<ResearchOutcome, lh_core::ResearchError> {
        let gate = ApprovalGate::new(&self.root, &self.session_db, self.project_grants.clone())
            .with_reviewer(Arc::new(FailClosedReviewer))
            .with_answerer(Arc::new(UnavailableAnswerer))
            .with_configuration(self.configuration.clone());
        let output = OutputRecorder::new(&self.session_db);
        run(ResearchRunRequest {
            workspace_root: self.root.clone(),
            launch,
            provider,
            model: "test/model".to_owned(),
            thinking: 0.0,
            provider_factory: None,
            configuration: self.configuration.clone(),
            tools: Arc::new(self.tools.clone()),
            approver: gate.approver(),
            call_entry: self.call_entry,
            output: &output,
            events: Arc::clone(&self.events) as Arc<dyn EventSink>,
            usage_recorder: None,
            interrupt,
            now: now_ts(),
        })
        .await
    }
}

impl Drop for ResearchFixture {
    fn drop(&mut self) {
        if let Some(base) = self.root.parent() {
            let _ = fs::remove_dir_all(base);
        }
    }
}
