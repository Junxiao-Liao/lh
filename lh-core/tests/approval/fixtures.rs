#![allow(clippy::unwrap_used, clippy::expect_used)]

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
    SharedConfiguration, WriteScope, bootstrap,
    testing::entry_tree::{EntryKind, EntryOrdinal, EntryTree},
    testing::project_state::ensure_state_tree,
    testing::provider::{ModelRequest, ModelResponse, Provider, ProviderError, ToolCall},
    testing::store::{SessionDatabase, SessionId, TimestampMs},
    testing::tools::{
        Action, Answer, AnswerError, Answerer, ApprovalDecisions, ApprovalGate, ApprovalMode,
        ApprovalPrompt, CommandAction, ExecutionLocation, GrantKey, GrantRecord, GrantScope,
        ReviewError, ReviewRequest, Reviewer, SessionGrants, ToolResult, Verdict,
        payload_tool_result, tool_call_payload,
    },
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

pub struct Fixture {
    pub root: PathBuf,
    pub id: SessionId,
}

pub struct Stores {
    pub database: SessionDatabase,
    pub entries: EntryTree,
    pub grants: SessionGrants,
    pub decisions: ApprovalDecisions,
}

impl Fixture {
    pub fn new() -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "lh-approval-{}-{time}-{serial}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        let root = lh_core::resolve_workspace_root(&root).unwrap();
        ensure_state_tree(&root).unwrap();
        Self {
            root,
            id: SessionId::new("approval").unwrap(),
        }
    }

    pub async fn stores(&self) -> Stores {
        self.stores_for(&self.id).await
    }

    pub async fn stores_for(&self, id: &SessionId) -> Stores {
        let database = bootstrap::open_session(
            &lh_core::testing::project_state::sessions_directory(&self.root),
            id,
            TimestampMs(0),
        )
        .await
        .unwrap();
        Stores {
            entries: EntryTree::new(&database),
            grants: SessionGrants::new(&database),
            decisions: ApprovalDecisions::new(&database),
            database,
        }
    }

    pub fn gate(&self, stores: &Stores) -> ApprovalGate {
        ApprovalGate::new(
            &self.root,
            &stores.database,
            bootstrap::open_project_grants(self.project_database()),
        )
    }

    /// A gate whose live configuration resolves the given permission mode,
    /// written through the real configuration writer at project scope.
    pub async fn configured_gate(&self, stores: &Stores, mode: ApprovalMode) -> ApprovalGate {
        let home = self.root.join("home");
        fs::create_dir_all(&home).unwrap();
        let mut writer = bootstrap::open_configuration_writer(
            self.project_database(),
            bootstrap::open_user_database(&home),
            Vec::new(),
        )
        .await
        .unwrap();
        writer
            .set(
                "approval.mode",
                mode.as_str(),
                WriteScope::Project,
                TimestampMs(1),
            )
            .await
            .unwrap();
        self.gate(stores)
            .with_configuration(SharedConfiguration::new(writer.configuration().clone()))
    }

    pub fn project_database(&self) -> bootstrap::ProjectDatabase {
        bootstrap::open_project_database(&self.root)
    }

    pub async fn call_entry(&self, entries: &EntryTree) -> EntryOrdinal {
        let call = ToolCall {
            call_id: "call-1".into(),
            tool_name: "bash".into(),
            arguments: "{}".into(),
        };
        entries
            .append(
                EntryKind::ToolCall,
                &tool_call_payload(&call).unwrap(),
                TimestampMs(1),
            )
            .await
            .unwrap()
            .ordinal
    }

    pub fn command(&self, command: &str) -> Action {
        Action::Command(CommandAction {
            command: command.into(),
            working_directory: self.root.clone(),
            location: ExecutionLocation::Host,
        })
    }

    pub fn write(&self, relative: &str, contents: &str) {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, contents).unwrap();
    }

    pub fn project_database_path(&self) -> PathBuf {
        self.root.join(".agents/config.db")
    }

    pub fn permissions_path(&self) -> PathBuf {
        self.root.join(".agents/permissions")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[derive(Clone, Debug)]
pub struct ReviewRecord {
    pub action: Action,
    pub working_directory: PathBuf,
    pub grants: Vec<GrantRecord>,
    pub recent_paths: Vec<PathBuf>,
    pub recent_hosts: Vec<String>,
}

pub struct ScriptedReviewer {
    verdicts: Mutex<VecDeque<Result<Verdict, ReviewError>>>,
    records: Arc<Mutex<Vec<ReviewRecord>>>,
}

impl ScriptedReviewer {
    pub fn new(verdicts: Vec<Result<Verdict, ReviewError>>) -> Self {
        Self {
            verdicts: Mutex::new(verdicts.into()),
            records: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn records(&self) -> Arc<Mutex<Vec<ReviewRecord>>> {
        Arc::clone(&self.records)
    }
}

#[async_trait::async_trait]
impl Reviewer for ScriptedReviewer {
    async fn review(&self, request: &ReviewRequest<'_>) -> Result<Verdict, ReviewError> {
        self.records.lock().unwrap().push(ReviewRecord {
            action: request.action.clone(),
            working_directory: request.working_directory.to_path_buf(),
            grants: request.grants.to_vec(),
            recent_paths: request.recent_paths.to_vec(),
            recent_hosts: request.recent_hosts.to_vec(),
        });
        self.verdicts
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Err(ReviewError::new("review script exhausted")))
    }
}

#[derive(Clone, Debug)]
pub struct PromptRecord {
    pub action: Action,
    pub verdict: Verdict,
    pub location: ExecutionLocation,
    pub scopes: Vec<GrantScope>,
    pub grant_key: Option<GrantKey>,
}

pub struct ScriptedAnswerer {
    answers: Mutex<VecDeque<Result<Answer, AnswerError>>>,
    prompts: Arc<Mutex<Vec<PromptRecord>>>,
}

impl ScriptedAnswerer {
    pub fn new(answers: Vec<Result<Answer, AnswerError>>) -> Self {
        Self {
            answers: Mutex::new(answers.into()),
            prompts: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn prompts(&self) -> Arc<Mutex<Vec<PromptRecord>>> {
        Arc::clone(&self.prompts)
    }
}

#[async_trait::async_trait]
impl Answerer for ScriptedAnswerer {
    async fn decide(&self, prompt: &ApprovalPrompt<'_>) -> Result<Answer, AnswerError> {
        self.prompts.lock().unwrap().push(PromptRecord {
            action: prompt.action.clone(),
            verdict: prompt.verdict.clone(),
            location: prompt.location,
            scopes: prompt.scopes.to_vec(),
            grant_key: prompt.grant_key.cloned(),
        });
        self.answers
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Err(AnswerError::new("answer script exhausted")))
    }
}

pub struct ScriptedProvider {
    responses: Mutex<VecDeque<ModelResponse>>,
}

impl ScriptedProvider {
    pub fn new(responses: Vec<ModelResponse>) -> Self {
        Self {
            responses: Mutex::new(responses.into()),
        }
    }
}

#[async_trait::async_trait]
impl Provider for ScriptedProvider {
    async fn complete(&self, _request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| ProviderError::new("provider script exhausted"))
    }
}

pub fn bash_call(command: &str) -> ToolCall {
    ToolCall {
        call_id: "call-1".into(),
        tool_name: "bash".into(),
        arguments: serde_json::json!({ "command": command }).to_string(),
    }
}

pub async fn tool_results(entries: &EntryTree) -> Vec<ToolResult> {
    entries
        .entries_after(None, 100.try_into().unwrap())
        .await
        .unwrap()
        .into_iter()
        .filter(|entry| entry.kind == EntryKind::ToolResult)
        .map(|entry| payload_tool_result(&entry.payload).unwrap())
        .collect()
}
