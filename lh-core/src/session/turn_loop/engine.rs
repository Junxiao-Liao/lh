use std::{
    path::PathBuf,
    sync::{Arc, Mutex, RwLock, atomic::AtomicBool},
};

use crate::{
    tools::tasks::TaskRegistry,
    configuration::SharedConfiguration,
    entry_tree::EntryTree,
    extensions::{LoadedExtensions, TrustDecider, capability::ExtensionTool},
    input_admission::InputAdmission,
    project_memory::ProjectMemory,
    provider::{CatalogStore, Provider},
    session::{RequestUsages, Session, SessionOwnership},
    session_events::EventSink,
    session_plan::{PlanWriter, SessionPlan},
    store::SessionDatabase,
    tools::{
        Answerer, ApprovalGate, BashExecutor, BashTool, EditSnapshots, EditTool, FileAccess,
        FullReads, MemoryTool, OutputFiles, OutputRecorder, PathWriteLocks, PlanTool,
        ProjectGrantStore, ReadTool, Reviewer, ToolRegistry, WriteTool,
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
    pub(super) tasks: Arc<TaskRegistry>,
    pub(super) approval: ApprovalGate,
    pub(super) events: Arc<dyn EventSink>,
    pub(super) interrupt_state: Arc<AtomicBool>,
    pub(super) turn_active: Arc<AtomicBool>,
    /// A manual compaction requested mid-turn: its optional instructions wait
    /// for the next completed interaction boundary.
    pub(super) pending_compaction: Arc<Mutex<Option<Option<String>>>>,
    pub(super) extensions: LoadedExtensions,
    pub(super) workspace_root: PathBuf,
    pub(super) session_id: String,
    pub(super) session_started: AtomicBool,
    #[cfg(feature = "sandbox")]
    pub(super) sandbox: Arc<crate::sandbox::SessionSandbox>,
}

impl SessionEngine {
    pub(crate) fn assemble(
        workspace_root: PathBuf,
        database: SessionDatabase,
        ownership: Arc<SessionOwnership>,
        capabilities: SessionCapabilities,
        project_grants: ProjectGrantStore,
        extensions: LoadedExtensions,
        interrupt_state: Arc<AtomicBool>,
    ) -> Self {
        let SessionCapabilities {
            provider,
            reviewer,
            answerer,
            mut tools,
            extensions: _,
            events,
            model,
            thinking,
            configuration,
            catalog,
            apply_provider,
            apply_model,
        } = capabilities;
        let session_id = database.id().as_str().to_owned();
        let plan = SessionPlan::new(&database);
        let plan_writer: Arc<dyn PlanWriter> =
            Arc::new(PlanUpdates::new(plan.clone(), Arc::clone(&events)));
        // The plan tool is parent-only: a child assembly omits this
        // registration, and a child's own store holds no parent plan.
        tools.register(Arc::new(PlanTool::new(Arc::clone(&plan_writer))));
        let memory = ProjectMemory::new(&workspace_root);
        // The memory tool is parent-only the same way: a child assembly omits
        // this registration and injects no parent memory index.
        tools.register(Arc::new(MemoryTool::new(
            memory.clone(),
            &workspace_root,
            &session_id,
        )));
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
            let grants = Arc::new(super::sandbox_grants::SandboxGrantReader::new(
                SessionGrants::new(&database),
                project_grants.clone(),
                workspace_root.clone(),
            ));
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| workspace_root.clone());
            let supervisor = Arc::new(SessionSandbox::new(
                workspace_root.clone(),
                session_id.clone(),
                sandbox_cache_directory(&home),
                configuration.clone(),
                grants,
            ));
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
        let tasks = Arc::new(TaskRegistry::new(
            &database,
            &workspace_root,
            &session_id,
            bash_executor,
            Arc::clone(&events),
            configuration.clone(),
        ));
        tools.register(Arc::new(BashTool::new(&workspace_root, Arc::clone(&tasks))));
        tools.register(Arc::new(ReadTool::new(
            &workspace_root,
            &session_id,
            configuration.clone(),
            full_reads.clone(),
            snapshots.clone(),
            file_access.clone(),
        )));
        tools.register(Arc::new(EditTool::new(
            &workspace_root,
            &session_id,
            configuration.clone(),
            full_reads.clone(),
            write_locks.clone(),
            snapshots.clone(),
            apply_provider.unwrap_or_else(|| Arc::clone(&provider)),
            apply_model.unwrap_or_else(|| model.clone()),
            file_access.clone(),
        )));
        tools.register(Arc::new(WriteTool::new(
            &workspace_root,
            &session_id,
            full_reads,
            write_locks.clone(),
            snapshots,
            file_access,
        )));
        for extension in &extensions.extensions {
            for tool in &extension.tools {
                tools.register(Arc::new(ExtensionTool::new(
                    Arc::clone(&extension.runtime),
                    tool.clone(),
                    extension.declared.clone(),
                    workspace_root.clone(),
                    session_id.clone(),
                    write_locks.clone(),
                )));
            }
        }
        Self {
            session: Session::new(&database),
            database: database.clone(),
            entry_tree: EntryTree::new(&database),
            input_admission: InputAdmission::new(&database),
            live_contexts: LiveContexts::new(&database),
            output_recorder: OutputRecorder::new(&database),
            output_files: OutputFiles::new(&database),
            usage: RequestUsages::new(&database),
            catalog,
            plan,
            plan_writer,
            memory,
            approval: ApprovalGate::new(&workspace_root, &database, project_grants)
                .with_reviewer(reviewer)
                .with_answerer(answerer)
                .with_configuration(configuration),
            ownership,
            provider,
            model: Arc::new(RwLock::new(model)),
            thinking,
            tools,
            tasks,
            events,
            interrupt_state,
            turn_active: Arc::new(AtomicBool::new(false)),
            pending_compaction: Arc::new(Mutex::new(None)),
            extensions,
            workspace_root,
            session_id,
            session_started: AtomicBool::new(false),
            #[cfg(feature = "sandbox")]
            sandbox,
        }
    }
}
