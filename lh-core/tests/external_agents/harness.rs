//! Shared fixture state: a workspace with configuration, a parent session,
//! a scripted gate and a child registry wired to the fixture ACP agent.

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Mutex, atomic::AtomicU64},
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::{
    Answer, SessionEvent, WriteScope,
    bootstrap,
    testing::agents::ChildSpawnRequest,
    testing::entry_tree::{EntryKind, EntryOrdinal, EntryTree, text_payload},
    testing::project_state::{ensure_state_tree, sessions_directory},
    testing::provider::ProviderSet,
    testing::session::children::{ChildAssembly, ChildRegistry, ChildSlots},
    testing::store::{SessionDatabase, SessionId, TimestampMs},
    testing::tools::{
        ApprovalGate, Answerer, ApprovalPrompt, ReviewRequest, Reviewer, Verdict,
    },
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

pub fn now() -> TimestampMs {
    TimestampMs(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64,
    )
}

pub struct RecordingSink {
    events: Mutex<Vec<SessionEvent>>,
}

impl RecordingSink {
    pub fn new() -> Self {
        Self {
            events: Mutex::new(Vec::new()),
        }
    }

    pub fn snapshot(&self) -> Vec<SessionEvent> {
        self.events.lock().unwrap().clone()
    }
}

impl lh_core::EventSink for RecordingSink {
    fn emit(&self, event: SessionEvent) {
        self.events.lock().unwrap().push(event);
    }
}

/// A scripted answerer: pops the next answer and records every prompt it
/// saw. An empty script fails the check instead of answering silently.
pub struct ScriptedAnswerer {
    answers: Mutex<VecDeque<Answer>>,
    pub prompts: Mutex<Vec<(String, String)>>,
}

impl ScriptedAnswerer {
    pub fn new(answers: Vec<Answer>) -> Arc<Self> {
        Arc::new(Self {
            answers: Mutex::new(answers.into()),
            prompts: Mutex::new(Vec::new()),
        })
    }

    pub fn prompt_count(&self) -> usize {
        self.prompts.lock().unwrap().len()
    }
}

#[async_trait::async_trait]
impl Answerer for ScriptedAnswerer {
    async fn decide(
        &self,
        prompt: &ApprovalPrompt<'_>,
    ) -> Result<Answer, lh_core::AnswerError> {
        self.prompts.lock().unwrap().push((
            prompt.action.kind().to_owned(),
            prompt.action.resource(),
        ));
        self.answers
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| lh_core::AnswerError::new("the answer script ran out"))
    }
}

pub struct FixedReviewer(pub lh_core::testing::tools::VerdictKind);

#[async_trait::async_trait]
impl Reviewer for FixedReviewer {
    async fn review(
        &self,
        _request: &ReviewRequest<'_>,
    ) -> Result<Verdict, lh_core::ReviewError> {
        Ok(match self.0 {
            lh_core::testing::tools::VerdictKind::Allow => Verdict::allow("fixture allow"),
            lh_core::testing::tools::VerdictKind::Ask => Verdict::ask("fixture ask"),
        })
    }
}

pub struct Fixture {
    pub root: PathBuf,
    pub home: PathBuf,
    pub parent_id: SessionId,
    pub events: Arc<RecordingSink>,
}

impl Fixture {
    pub fn new(label: &str) -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_FIXTURE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "lh-external-{}-{time}-{serial}",
            std::process::id()
        ));
        std::fs::create_dir(&root).unwrap();
        ensure_state_tree(&root).unwrap();
        let home = root.join("home");
        std::fs::create_dir_all(&home).unwrap();
        Self {
            root,
            home,
            parent_id: SessionId::new(format!("external-{label}")).unwrap(),
            events: Arc::new(RecordingSink::new()),
        }
    }

    pub async fn configuration(&self, writes: &[(&str, &str)]) -> lh_core::SharedConfiguration {
        let owned: Vec<(String, String)> = writes
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();
        self.configuration_owned(&owned).await
    }

    pub async fn configuration_owned(
        &self,
        writes: &[(String, String)],
    ) -> lh_core::SharedConfiguration {
        let scoped: Vec<(String, String, WriteScope)> = writes
            .iter()
            .map(|(key, value)| (key.clone(), value.clone(), WriteScope::Project))
            .collect();
        self.configuration_scoped(&scoped).await
    }

    pub async fn configuration_scoped(
        &self,
        writes: &[(String, String, WriteScope)],
    ) -> lh_core::SharedConfiguration {
        let mut writer = bootstrap::open_configuration_writer(
            bootstrap::open_project_database(&self.root),
            bootstrap::open_user_database(&self.home),
            Vec::new(),
        )
        .await
        .unwrap();
        for (key, value, scope) in writes {
            writer.set(key, value, *scope, TimestampMs(1)).await.unwrap();
        }
        lh_core::SharedConfiguration::new(writer.configuration().clone())
    }

    pub async fn parent_database(&self) -> SessionDatabase {
        bootstrap::open_session(&sessions_directory(&self.root), &self.parent_id, TimestampMs(0))
            .await
            .unwrap()
    }

    /// The spawn call entry the gate audits against.
    pub async fn call_entry(&self, database: &SessionDatabase) -> EntryOrdinal {
        EntryTree::new(database)
            .append(
                EntryKind::UserMessage,
                &text_payload("delegate this").unwrap(),
                now(),
            )
            .await
            .unwrap()
            .ordinal
    }

    pub fn agent_command(&self) -> String {
        std::env::current_exe().unwrap().display().to_string()
    }

    /// Configuration writes declaring one named external entry without changing
    /// `subagents.backend`. The pidfile and marker travel through the entry's env.
    pub fn entry_writes(&self, name: &str, profile: &str, marker: &str) -> Vec<(String, String)> {
        let pidfile = self.root.join(format!("agent-{name}-{profile}.pid"));
        vec![
            (
                format!("subagents.external.{name}.command"),
                self.agent_command(),
            ),
            (
                format!("subagents.external.{name}.args"),
                format!(r#"["agent","{profile}"]"#),
            ),
            (
                format!("subagents.external.{name}.env"),
                format!(
                    r#"{{"LH_TEST_MARKER":"{marker}","LH_TEST_AGENT_PIDFILE":"{}"}}"#,
                    pidfile.display()
                ),
            ),
            (
                format!("subagents.external.{name}.description"),
                format!("the {name} harness"),
            ),
        ]
    }

    /// Configuration writes declaring the fixture entry and selecting it as
    /// `subagents.backend`.
    pub fn external_writes(&self, profile: &str) -> Vec<(String, String)> {
        let mut writes = vec![("subagents.backend".to_owned(), "fixture".to_owned())];
        writes.extend(self.entry_writes("fixture", profile, "entry-env"));
        writes
    }

    pub fn pidfile(&self, profile: &str) -> PathBuf {
        self.root.join(format!("agent-fixture-{profile}.pid"))
    }

    pub async fn gate(
        &self,
        database: &SessionDatabase,
        configuration: &lh_core::SharedConfiguration,
        answerer: Arc<dyn Answerer>,
        reviewer: Arc<dyn Reviewer>,
    ) -> Arc<ApprovalGate> {
        Arc::new(
            ApprovalGate::new(
                &self.root,
                database,
                bootstrap::open_project_grants(bootstrap::open_project_database(&self.root)),
            )
            .with_answerer(answerer)
            .with_reviewer(reviewer)
            .with_configuration(configuration.clone()),
        )
    }

    pub async fn registry(
        &self,
        database: &SessionDatabase,
        configuration: &lh_core::SharedConfiguration,
        gate: Arc<ApprovalGate>,
    ) -> ChildRegistry {
        let assembly = ChildAssembly {
            workspace_root: self.root.clone(),
            parent_id: self.parent_id.clone(),
            parent_database: database.clone(),
            configuration: configuration.clone(),
            provider_factory: self.provider_factory().await,
            catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&self.home)),
            reviewer: Arc::new(lh_core::FailClosedReviewer),
            answerer: Arc::new(lh_core::UnavailableAnswerer),
            project_grants: bootstrap::open_project_grants(bootstrap::open_project_database(
                &self.root,
            )),
            extensions: Vec::new(),
            events: Arc::clone(&self.events) as Arc<dyn lh_core::EventSink>,
            thinking: 0.0,
            opener: {
                let sessions = sessions_directory(&self.root);
                Arc::new(move |id, now| {
                    let sessions = sessions.clone();
                    Box::pin(async move { bootstrap::open_session(&sessions, &id, now).await })
                })
            },
            parent_gate: gate,
            #[cfg(feature = "sandbox")]
            sandbox: Arc::new(lh_core::testing::sandbox::SessionSandbox::new(
                self.root.clone(),
                self.parent_id.as_str().to_owned(),
                lh_core::testing::project_state::sandbox_cache_directory(&self.home),
                configuration.clone(),
                Arc::new(NoGrants),
            )),
        };
        ChildRegistry::new(database, assembly, Arc::new(ChildSlots::new()))
    }

    async fn provider_factory(&self) -> lh_core::testing::provider::ProviderFactory {
        let user = bootstrap::open_user_database(&self.home);
        let empty = lh_core::testing::extensions::LoadedExtensions {
            extensions: Vec::new(),
            errors: Vec::new(),
        };
        let catalog = bootstrap::build_catalog_fetcher(&user, &empty);
        let credentials = bootstrap::open_credential_store(bootstrap::open_auth_database(&self.home));
        let login = bootstrap::build_openai_login(credentials.clone());
        bootstrap::build_provider_factory(ProviderSet::new(Vec::new()).0, credentials, catalog, login)
    }

    pub fn request(&self, task: &str, background: bool, call_entry: EntryOrdinal) -> ChildSpawnRequest {
        ChildSpawnRequest {
            backend: "fixture".to_owned(),
            agent: "fixture".to_owned(),
            task: task.to_owned(),
            label: task.to_owned(),
            model: None,
            background,
            notify_parent: true,
            child_id: None,
            call_entry,
            now: now(),
        }
    }
}

#[cfg(feature = "sandbox")]
struct NoGrants;

#[cfg(feature = "sandbox")]
#[async_trait::async_trait]
impl lh_core::testing::sandbox::AccessGrants for NoGrants {
    async fn readable_paths(&self) -> Vec<PathBuf> {
        Vec::new()
    }
    async fn harness_write(&self) -> bool {
        false
    }
    async fn egress_hosts(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Waits until the fixture adapter process is gone; the SDK kills the
/// process group when the connection closes.
pub async fn process_gone(pidfile: &PathBuf) -> bool {
    let Ok(text) = std::fs::read_to_string(pidfile) else {
        return false;
    };
    let Ok(pid) = text.trim().parse::<i32>() else {
        return false;
    };
    for _ in 0..100 {
        if unsafe { libc::kill(pid, 0) } != 0 {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    false
}