use std::{
    path::PathBuf,
    sync::{Arc, Mutex, RwLock, atomic::AtomicBool},
};

use crate::{
    tools::tasks::TaskRegistry,
    configuration::SharedConfiguration,
    entry_tree::EntryTree,
    extensions::{ExtensionManagerTool, LoadedExtensions, TrustDecider, capability::ExtensionTool},
    input_admission::InputAdmission,
    project_memory::ProjectMemory,
    provider::{CatalogStore, CredentialStore, Provider, ProviderFactory, Usage},
    research::ResearchUsageRecorder,
    session::{
        ChildAssembly, ChildDatabaseOpener, ChildRegistry, ChildSlots, RequestUsages, Session,
        SessionOwnership,
    },
    session_debug_log::SessionDebugLog,
    session_events::{EventSink, SessionEvent},
    session_plan::{PlanWriter, SessionPlan},
    skills::{SkillTool, discover as discover_skills},
    store::SessionDatabase,
    tools::{
        Answerer, ApprovalGate, AskTool, BashExecutor, BashTool, EditSnapshots, EditTool,
        FileAccess, FullReads, MemoryTool, OutputFiles, OutputRecorder, PathWriteLocks, PlanTool,
        ProjectGrantStore, QuestionAsker, ReadTool, Reviewer, ToolPolicy, ToolRegistry, WriteTool,
    },
};
#[cfg(not(feature = "sandbox"))]
use crate::tools::{HostBashExecutor, HostFileAccess};

use super::{context::LiveContexts, plan_updates::PlanUpdates};

/// How the frontend asks the composition root to load extensions: the user
/// home, explicit development paths and the one-time project trust decider.
pub struct ExtensionRequest {
    pub home: PathBuf,
    pub explicit_paths: Vec<PathBuf>,
    pub trust: Arc<dyn TrustDecider>,
}

/// The model, deciders and tools the frontend hands the composition root.
pub struct SessionCapabilities {
    pub provider: Arc<dyn Provider>,
    pub reviewer: Arc<dyn Reviewer>,
    pub answerer: Arc<dyn Answerer>,
    pub asker: Arc<dyn QuestionAsker>,
    pub tools: ToolRegistry,
    pub extensions: Option<ExtensionRequest>,
    pub events: Arc<dyn EventSink>,
    pub model: String,
    pub thinking: f64,
    pub configuration: SharedConfiguration,
    /// The cached model catalog the context budget reads windows from.
    pub catalog: CatalogStore,
    /// The lazy-edit fast-apply provider and model; `None` uses the session
    /// provider and model.
    pub apply_provider: Option<Arc<dyn Provider>>,
    pub apply_model: Option<String>,
    /// Resolves auxiliary models (child sessions) to their own providers.
    pub provider_factory: Option<ProviderFactory>,
}

/// The child half of an assembly: the agent prompt replaces the parent prefix
/// sections, the tool policy constrains the gate before any mode, the allowlist
/// constrains the registry, and usage reconciles into the parent's totals.
pub(crate) struct ChildContext {
    pub agent_prompt: String,
    pub policy: ToolPolicy,
    pub allowed_tools: &'static [&'static str],
    pub parent_usage: RequestUsages,
    #[cfg(feature = "sandbox")]
    pub sandbox: Arc<crate::sandbox::SessionSandbox>,
}

/// The per-session capability bundle. The composition root assembles it once;
/// the turn-loop orchestrator borrows it and never constructs stores or
/// installs deciders itself.
pub struct SessionEngine {
    pub(super) session: Session,
    pub(super) database: SessionDatabase,
    pub(super) entry_tree: EntryTree,
    pub(super) input_admission: InputAdmission,
    pub(super) live_contexts: LiveContexts,
    pub(super) output_recorder: OutputRecorder,
    pub(super) output_files: OutputFiles,
    pub(super) usage: RequestUsages,
    pub(super) catalog: CatalogStore,
    pub(super) plan: SessionPlan,
    pub(super) plan_writer: Arc<dyn PlanWriter>,
    pub(super) memory: ProjectMemory,
    pub(super) ownership: Arc<SessionOwnership>,
    pub(super) provider: Arc<dyn Provider>,
    pub(super) model: Arc<RwLock<String>>,
    pub(super) thinking: f64,
    pub(super) tools: ToolRegistry,
    pub(super) research_tools: Arc<ToolRegistry>,
    pub(super) tasks: Arc<TaskRegistry>,
    pub(super) approval: Arc<ApprovalGate>,
    pub(super) events: Arc<dyn EventSink>,
    pub(super) interrupt_state: Arc<AtomicBool>,
    pub(super) turn_active: Arc<AtomicBool>,
    /// A manual compaction requested mid-turn: its optional instructions wait
    /// for the next completed interaction boundary.
    pub(super) pending_compaction: Arc<Mutex<Option<Option<String>>>>,
    /// A user subtask requested mid-turn: it runs at the next completed
    /// interaction boundary and its report joins the next request.
    pub(super) pending_subtask: Arc<Mutex<Option<super::subtask::SubtaskRequest>>>,
    pub(super) provider_factory: Option<ProviderFactory>,
    pub(super) extensions: LoadedExtensions,
    pub(super) configuration: SharedConfiguration,
    pub(super) children: Option<Arc<ChildRegistry>>,
    pub(super) child_prompt: Option<String>,
    pub(super) parent_usage: Option<RequestUsages>,
    pub(super) workspace_root: PathBuf,
    pub(super) extension_home: Option<PathBuf>,
    pub(super) session_id: String,
    pub(super) debug_log: Arc<SessionDebugLog>,
    pub(super) session_started: AtomicBool,
    #[cfg(feature = "sandbox")]
    pub(super) sandbox: Arc<crate::sandbox::SessionSandbox>,
}

impl SessionEngine {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn assemble(
        workspace_root: PathBuf,
        database: SessionDatabase,
        ownership: Arc<SessionOwnership>,
        capabilities: SessionCapabilities,
        project_grants: ProjectGrantStore,
        extensions: LoadedExtensions,
        extension_credentials: Option<CredentialStore>,
        extension_manager: Option<Arc<ExtensionManagerTool>>,
        interrupt_state: Arc<AtomicBool>,
        child_opener: ChildDatabaseOpener,
    ) -> Self {
        Self::assemble_inner(
            workspace_root,
            database,
            ownership,
            capabilities,
            project_grants,
            extensions,
            extension_credentials,
            extension_manager,
            interrupt_state,
            None,
            Some(child_opener),
            ToolPolicy::Normal,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn assemble_headless(
        workspace_root: PathBuf,
        database: SessionDatabase,
        ownership: Arc<SessionOwnership>,
        capabilities: SessionCapabilities,
        project_grants: ProjectGrantStore,
        extensions: LoadedExtensions,
        extension_credentials: Option<CredentialStore>,
        extension_manager: Option<Arc<ExtensionManagerTool>>,
        interrupt_state: Arc<AtomicBool>,
        child_opener: ChildDatabaseOpener,
        allow_mutations: bool,
    ) -> Self {
        Self::assemble_inner(
            workspace_root,
            database,
            ownership,
            capabilities,
            project_grants,
            extensions,
            extension_credentials,
            extension_manager,
            interrupt_state,
            None,
            Some(child_opener),
            ToolPolicy::Headless { allow_mutations },
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn assemble_child(
        workspace_root: PathBuf,
        database: SessionDatabase,
        ownership: Arc<SessionOwnership>,
        capabilities: SessionCapabilities,
        project_grants: ProjectGrantStore,
        extensions: LoadedExtensions,
        interrupt_state: Arc<AtomicBool>,
        child: ChildContext,
    ) -> Self {
        let policy = child.policy;
        Self::assemble_inner(
            workspace_root,
            database,
            ownership,
            capabilities,
            project_grants,
            extensions,
            None,
            None,
            interrupt_state,
            Some(child),
            None,
            policy,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn assemble_inner(
        workspace_root: PathBuf,
        database: SessionDatabase,
        ownership: Arc<SessionOwnership>,
        capabilities: SessionCapabilities,
        project_grants: ProjectGrantStore,
        extensions: LoadedExtensions,
        extension_credentials: Option<CredentialStore>,
        extension_manager: Option<Arc<ExtensionManagerTool>>,
        interrupt_state: Arc<AtomicBool>,
        child: Option<ChildContext>,
        child_opener: Option<ChildDatabaseOpener>,
        policy: ToolPolicy,
    ) -> Self {
        let SessionCapabilities {
            provider,
            reviewer,
            answerer,
            asker,
            mut tools,
            extensions: extension_request,
            events,
            model,
            thinking,
            configuration,
            catalog,
            apply_provider,
            apply_model,
            provider_factory,
        } = capabilities;
        let extension_home = extension_request.as_ref().map(|request| request.home.clone());
        let session_id = database.id().as_str().to_owned();
        let debug_log = SessionDebugLog::new(&workspace_root, &session_id, configuration.clone());
        let plan = SessionPlan::new(&database);
        let plan_writer: Arc<dyn PlanWriter> =
            Arc::new(PlanUpdates::new(plan.clone(), Arc::clone(&events)));
        let memory = ProjectMemory::new(&workspace_root);
        if child.is_none() {
            tools.register(Arc::new(PlanTool::new(Arc::clone(&plan_writer))));
            tools.register(Arc::new(AskTool::new(Arc::clone(&asker))));
            tools.register(Arc::new(MemoryTool::new(
                memory.clone(),
                &workspace_root,
                &session_id,
            )));
            tools.register(Arc::new(SkillTool::new(
                workspace_root.clone(),
                extension_home.clone(),
            )));
            if let Some(manager) = extension_manager {
                tools.register(manager);
            }
            for diagnostic in discover_skills(&workspace_root, extension_home.as_deref()).diagnostics {
                events.emit(SessionEvent::SystemNotice {
                    message: format!("{}: {}", diagnostic.path.display(), diagnostic.detail),
                });
            }
        }
        let allowed = |name: &str| match &child {
            Some(child) => child.allowed_tools.contains(&name),
            None => true,
        };
        let full_reads = FullReads::new();
        let write_locks = PathWriteLocks::new();
        let snapshots = EditSnapshots::new();
        #[cfg(feature = "sandbox")]
        let (bash_executor, file_access, sandbox) = {
            use crate::{
                project_state::sandbox_cache_directory,
                sandbox::{GuestBashExecutor, GuestFileAccess, SessionSandbox},
                tools::SessionGrants,
            };
            // A child shares the session's guest: one VM per session, and the
            // child's tool policy still applies before dispatch.
            let supervisor = match &child {
                Some(child) => Arc::clone(&child.sandbox),
                None => {
                    let grants = Arc::new(super::sandbox_grants::SandboxGrantReader::new(
                        SessionGrants::new(&database),
                        project_grants.clone(),
                        workspace_root.clone(),
                    ));
                    let home = std::env::var_os("HOME")
                        .map(PathBuf::from)
                        .unwrap_or_else(|| workspace_root.clone());
                    Arc::new(
                        SessionSandbox::new(
                            workspace_root.clone(),
                            session_id.clone(),
                            sandbox_cache_directory(&home),
                            configuration.clone(),
                            grants,
                        )
                        .with_debug_log(Arc::clone(&debug_log)),
                    )
                }
            };
            (
                Arc::new(GuestBashExecutor::new(supervisor.clone())) as Arc<dyn BashExecutor>,
                Arc::new(GuestFileAccess::new(supervisor.clone())) as Arc<dyn FileAccess>,
                supervisor,
            )
        };
        #[cfg(not(feature = "sandbox"))]
        let (bash_executor, file_access) = (
            Arc::new(HostBashExecutor) as Arc<dyn BashExecutor>,
            Arc::new(HostFileAccess) as Arc<dyn FileAccess>,
        );
        let tasks = Arc::new(
            TaskRegistry::new(
                &database,
                &workspace_root,
                &session_id,
                bash_executor,
                Arc::clone(&events),
                configuration.clone(),
            )
            .with_debug_log(Arc::clone(&debug_log)),
        );
        if allowed("bash") {
            tools.register(Arc::new(BashTool::new(&workspace_root, Arc::clone(&tasks))));
        }
        if allowed("read") {
            tools.register(Arc::new(ReadTool::new(
                &workspace_root,
                &session_id,
                configuration.clone(),
                full_reads.clone(),
                snapshots.clone(),
                file_access.clone(),
            )));
        }
        if allowed("edit") {
            tools.register(Arc::new(
                EditTool::new(
                    &workspace_root,
                    &session_id,
                    configuration.clone(),
                    full_reads.clone(),
                    write_locks.clone(),
                    snapshots.clone(),
                    apply_provider.unwrap_or_else(|| Arc::clone(&provider)),
                    apply_model.unwrap_or_else(|| model.clone()),
                    file_access.clone(),
                )
                .with_debug_log(Arc::clone(&debug_log)),
            ));
        }
        if allowed("write") {
            tools.register(Arc::new(WriteTool::new(
                &workspace_root,
                &session_id,
                full_reads,
                write_locks.clone(),
                snapshots,
                file_access,
            )));
        }
        for extension in &extensions.extensions {
            for tool in &extension.tools {
                tools.register(Arc::new(ExtensionTool::new(
                    extension.name.clone(),
                    Arc::clone(&extension.runtime),
                    tool.clone(),
                    extension.declared.clone(),
                    extension.config_keys.clone(),
                    extension.secrets.clone(),
                    workspace_root.clone(),
                    session_id.clone(),
                    write_locks.clone(),
                    Some(configuration.clone()),
                    extension_credentials.clone(),
                )));
            }
        }
        for error in &extensions.errors {
            events.emit(SessionEvent::SystemNotice {
                message: error.to_string(),
            });
        }
        // The parent gate is shared: an external child's harness permission
        // requests route through it, so the registry receives the same Arc.
        let approval = {
            let gate = ApprovalGate::new(&workspace_root, &database, project_grants.clone())
                .with_reviewer(Arc::clone(&reviewer))
                .with_answerer(Arc::clone(&answerer))
                .with_configuration(configuration.clone())
                .with_debug_log(Arc::clone(&debug_log))
                .with_policy(policy);
            Arc::new(gate)
        };
        // The child registry is parent-only and needs the auxiliary-model
        // factory and the composition root's database opener; without them
        // the session simply cannot delegate.
        let children = match (&child, &provider_factory, child_opener) {
            (None, Some(factory), Some(opener)) => {
                let assembly = ChildAssembly {
                    workspace_root: workspace_root.clone(),
                    parent_id: database.id().clone(),
                    parent_database: database.clone(),
                    configuration: configuration.clone(),
                    provider_factory: factory.clone(),
                    catalog: catalog.clone(),
                    reviewer: Arc::clone(&reviewer),
                    answerer: Arc::clone(&answerer),
                    project_grants: project_grants.clone(),
                    extensions: extensions.extensions.clone(),
                    events: Arc::clone(&events),
                    thinking,
                    opener,
                    parent_gate: Arc::clone(&approval),
                    #[cfg(feature = "sandbox")]
                    sandbox: Arc::clone(&sandbox),
                };
                Some(Arc::new(ChildRegistry::with_debug_log(
                    &database,
                    assembly,
                    ChildSlots::process(),
                    Arc::clone(&debug_log),
                )))
            }
            _ => None,
        };
        if let (Some(children), Some(factory)) = (&children, &provider_factory) {
            let spawner = Arc::clone(children) as Arc<dyn crate::agents::ChildSpawner>;
            tools.register(Arc::new(crate::agents::SubagentTool::new(
                Arc::clone(&spawner),
                configuration.clone(),
                catalog.clone(),
                factory.providers().clone(),
            )));
            tools.register(Arc::new(crate::workflows::WorkflowTool::new(
                spawner,
                configuration.clone(),
                catalog.clone(),
                factory.providers().clone(),
                database.clone(),
                Arc::clone(&events),
            )));
        }
        let model_lock = Arc::new(RwLock::new(model));
        let research_tools = Arc::new(tools.clone());
        let usage_store = RequestUsages::new(&database);
        if child.is_none() {
            let usage_recorder: Arc<dyn ResearchUsageRecorder> =
                Arc::new(SessionResearchUsageRecorder::new(usage_store.clone()));
            tools.register(Arc::new(crate::research::ResearchTool::new(
                workspace_root.clone(),
                database.id().clone(),
                Arc::clone(&provider),
                Arc::clone(&model_lock),
                thinking,
                provider_factory.clone(),
                configuration.clone(),
                Arc::clone(&research_tools),
                Arc::clone(&events),
                Some(usage_recorder),
            )));
        }
        Self {
            session: Session::new(&database),
            database: database.clone(),
            entry_tree: EntryTree::new(&database),
            input_admission: InputAdmission::new(&database),
            live_contexts: LiveContexts::new(&database),
            output_recorder: OutputRecorder::new(&database),
            output_files: OutputFiles::new(&database),
            usage: usage_store,
            catalog,
            plan,
            plan_writer,
            memory,
            approval,
            ownership,
            provider,
            model: model_lock,
            thinking,
            tools,
            research_tools,
            tasks,
            events,
            interrupt_state,
            turn_active: Arc::new(AtomicBool::new(false)),
            pending_compaction: Arc::new(Mutex::new(None)),
            pending_subtask: Arc::new(Mutex::new(None)),
            provider_factory,
            extensions,
            configuration,
            children,
            child_prompt: child.as_ref().map(|child| child.agent_prompt.clone()),
            parent_usage: child.map(|child| child.parent_usage),
            workspace_root,
            extension_home,
            session_id,
            debug_log,
            session_started: AtomicBool::new(false),
            #[cfg(feature = "sandbox")]
            sandbox,
        }
    }
}

pub(super) struct SessionResearchUsageRecorder {
    usage: RequestUsages,
}

impl SessionResearchUsageRecorder {
    pub(super) fn new(usage: RequestUsages) -> Self {
        Self { usage }
    }
}

#[async_trait::async_trait]
impl ResearchUsageRecorder for SessionResearchUsageRecorder {
    async fn record(
        &self,
        model: &str,
        usage: Option<Usage>,
        duration_ms: u64,
        now: crate::store::TimestampMs,
    ) {
        let _ = self
            .usage
            .record(
                crate::session_events::RequestKind::Research,
                model,
                None,
                usage,
                duration_ms,
                now,
            )
            .await;
    }
}
