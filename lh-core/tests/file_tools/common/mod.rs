#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, atomic::AtomicBool},
};

use lh_core::{
    Answer, AnswerError, Answerer, ApprovalPrompt, ConfigurationWriter, NullEventSink, ReviewError,
    ReviewRequest, Reviewer, SessionId, SharedConfiguration, TimestampMs, ToolCall,
    ToolCallContext, ToolProgress, Verdict, WriteScope, bootstrap,
    testing::{
        entry_tree::{EntryKind, EntryTree},
        tools::{
            ApprovalGate, EditSnapshots, EditTool, FullReads, HostFileAccess, OutputRecorder,
            PathWriteLocks, ReadTool, WriteTool, tool_call_payload,
        },
    },
};

pub struct Fixture {
    pub root: PathBuf,
    pub home: PathBuf,
    pub id: SessionId,
    pub database: lh_core::SessionDatabase,
    pub project: bootstrap::ProjectDatabase,
    pub entries: EntryTree,
    pub output: OutputRecorder,
    pub full_reads: FullReads,
    pub locks: PathWriteLocks,
    pub snapshots: EditSnapshots,
    pub configuration: SharedConfiguration,
    pub writer: ConfigurationWriter,
}

impl Fixture {
    pub async fn new(name: &str) -> Fixture {
        let serial = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "lh-file-tools-{name}-{}-{serial}",
            std::process::id()
        ));
        let root = base.join("workspace");
        let home = base.join("home");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        lh_core::ensure_state_tree(&root).unwrap();
        let id = SessionId::new(format!("s-{name}")).unwrap();
        let database =
            bootstrap::open_session(&lh_core::sessions_directory(&root), &id, TimestampMs(1))
                .await
                .unwrap();
        let project = bootstrap::open_project_database(&root);
        let user = bootstrap::open_user_database(&home);
        let mut writer = bootstrap::open_configuration_writer(project.clone(), user, Vec::new())
            .await
            .unwrap();
        // The mechanism checks run in auto so an allowing reviewer runs the
        // mutation; the denial-path checks switch back to manual explicitly.
        writer
            .set("approval.mode", "auto", WriteScope::Project, TimestampMs(1))
            .await
            .unwrap();
        let configuration = SharedConfiguration::new(writer.configuration().clone());
        Fixture {
            entries: EntryTree::new(&database),
            output: OutputRecorder::new(&database),
            root,
            home,
            id,
            database,
            project,
            full_reads: FullReads::new(),
            locks: PathWriteLocks::new(),
            snapshots: EditSnapshots::new(),
            configuration,
            writer,
        }
    }

    pub fn gate(&self, reviewer: Arc<dyn Reviewer>, answerer: Arc<dyn Answerer>) -> ApprovalGate {
        ApprovalGate::new(
            &self.root,
            &self.database,
            bootstrap::open_project_grants(self.project.clone()),
        )
        .with_reviewer(reviewer)
        .with_answerer(answerer)
        .with_configuration(self.configuration.clone())
    }

    pub async fn context<'a>(
        &'a self,
        gate: &'a ApprovalGate,
        call: &ToolCall,
    ) -> ToolCallContext<'a> {
        let entry = self
            .entries
            .append(
                EntryKind::ToolCall,
                &tool_call_payload(call).unwrap(),
                TimestampMs(2),
            )
            .await
            .unwrap();
        ToolCallContext {
            call_entry: entry.ordinal,
            now: TimestampMs(2),
            interrupt: Arc::new(AtomicBool::new(false)),
            approval: gate.approver(),
            output: &self.output,
            progress: ToolProgress::new(Arc::new(NullEventSink), call.call_id.clone()),
        }
    }

    pub fn read_tool(&self) -> ReadTool {
        ReadTool::new(
            &self.root,
            self.id.as_str(),
            self.configuration.clone(),
            self.full_reads.clone(),
            self.snapshots.clone(),
            Arc::new(HostFileAccess),
        )
    }

    pub fn edit_tool(&self, apply_provider: Arc<dyn lh_core::Provider>) -> EditTool {
        EditTool::new(
            &self.root,
            self.id.as_str(),
            self.configuration.clone(),
            self.full_reads.clone(),
            self.locks.clone(),
            self.snapshots.clone(),
            apply_provider,
            "stub/apply".to_owned(),
            Arc::new(HostFileAccess),
        )
    }

    pub fn write_tool(&self) -> WriteTool {
        WriteTool::new(
            &self.root,
            self.id.as_str(),
            self.full_reads.clone(),
            self.locks.clone(),
            self.snapshots.clone(),
            Arc::new(HostFileAccess),
        )
    }

    pub async fn set_approval_mode(&mut self, mode: &str) {
        self.writer
            .set("approval.mode", mode, WriteScope::Project, TimestampMs(3))
            .await
            .unwrap();
        self.configuration
            .replace(self.writer.configuration().clone());
    }

    pub async fn set_mode(&mut self, mode: &str) {
        self.writer
            .set("edit.mode", mode, WriteScope::Project, TimestampMs(3))
            .await
            .unwrap();
        self.configuration
            .replace(self.writer.configuration().clone());
    }

    pub fn write_file(&self, relative: &str, content: &str) -> PathBuf {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&path, content).unwrap();
        path
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(base) = self.root.parent() {
            let _ = std::fs::remove_dir_all(base);
        }
    }
}

pub fn call(tool: &str, arguments: serde_json::Value) -> ToolCall {
    ToolCall {
        call_id: format!("call-{tool}"),
        tool_name: tool.to_owned(),
        arguments: arguments.to_string(),
    }
}

pub struct ScriptedReviewer {
    verdicts: Mutex<Vec<Result<Verdict, ReviewError>>>,
    pub requests: Mutex<Vec<String>>,
}

impl ScriptedReviewer {
    pub fn new(verdicts: Vec<Result<Verdict, ReviewError>>) -> Self {
        Self {
            verdicts: Mutex::new(verdicts),
            requests: Mutex::new(Vec::new()),
        }
    }

    pub fn silent() -> Arc<Self> {
        Arc::new(Self::new(Vec::new()))
    }
}

#[async_trait::async_trait]
impl Reviewer for ScriptedReviewer {
    async fn review(&self, request: &ReviewRequest<'_>) -> Result<Verdict, ReviewError> {
        self.requests
            .lock()
            .unwrap()
            .push(request.action.resource());
        let mut verdicts = self.verdicts.lock().unwrap();
        if verdicts.is_empty() {
            return Err(ReviewError::new("no scripted verdict left"));
        }
        verdicts.remove(0)
    }
}

pub struct ScriptedAnswerer {
    answers: Mutex<Vec<Result<Answer, AnswerError>>>,
    pub prompts: Mutex<Vec<String>>,
}

impl ScriptedAnswerer {
    pub fn new(answers: Vec<Result<Answer, AnswerError>>) -> Self {
        Self {
            answers: Mutex::new(answers),
            prompts: Mutex::new(Vec::new()),
        }
    }
}

#[async_trait::async_trait]
impl Answerer for ScriptedAnswerer {
    async fn decide(&self, prompt: &ApprovalPrompt<'_>) -> Result<Answer, AnswerError> {
        self.prompts.lock().unwrap().push(prompt.action.resource());
        let mut answers = self.answers.lock().unwrap();
        if answers.is_empty() {
            return Err(AnswerError::new("no scripted answer left"));
        }
        answers.remove(0)
    }
}

pub fn allow_once() -> (Arc<ScriptedReviewer>, Arc<ScriptedAnswerer>) {
    (
        Arc::new(ScriptedReviewer::new(vec![Ok(Verdict::ask("review"))])),
        Arc::new(ScriptedAnswerer::new(vec![Ok(Answer::Once)])),
    )
}

pub struct ScriptedProvider {
    pub responses: Mutex<Vec<lh_core::ModelResponse>>,
    pub requests: Mutex<Vec<lh_core::ModelRequest>>,
}

impl ScriptedProvider {
    pub fn new(responses: Vec<lh_core::ModelResponse>) -> Arc<Self> {
        Arc::new(Self {
            responses: Mutex::new(responses),
            requests: Mutex::new(Vec::new()),
        })
    }
}

#[async_trait::async_trait]
impl lh_core::Provider for ScriptedProvider {
    async fn complete(
        &self,
        request: &lh_core::ModelRequest,
    ) -> Result<lh_core::ModelResponse, lh_core::ProviderError> {
        self.requests.lock().unwrap().push(request.clone());
        let mut responses = self.responses.lock().unwrap();
        if responses.is_empty() {
            return Err(lh_core::ProviderError::outage("stub", "no response left"));
        }
        Ok(responses.remove(0))
    }
}

pub fn text_response(text: &str) -> lh_core::ModelResponse {
    lh_core::ModelResponse {
        text: Some(text.to_owned()),
        tool_calls: Vec::new(),
        usage: None,
        ..Default::default()
    }
}
pub struct AllowReviewer;

#[async_trait::async_trait]
impl Reviewer for AllowReviewer {
    async fn review(&self, _request: &ReviewRequest<'_>) -> Result<Verdict, ReviewError> {
        Ok(Verdict::allow("allowed by test"))
    }
}

pub fn permissive() -> (Arc<dyn Reviewer>, Arc<dyn Answerer>) {
    (
        Arc::new(AllowReviewer),
        Arc::new(ScriptedAnswerer::new(vec![])),
    )
}
