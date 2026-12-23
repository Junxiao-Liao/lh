use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU64, Ordering},
    },
};

use crate::{
    configuration::SharedConfiguration,
    entry_tree::EntryTree,
    extensions::{LoadedExtensions, TrustDecider},
    input_admission::InputAdmission,
    project_memory::ProjectMemory,
    provider::{CatalogStore, CredentialStore, Provider, ProviderFactory, SwappableProvider},
    session::{ChildDatabaseOpeners, ChildRegistry, RequestUsages, Session, SessionOwnership},
    session_debug_log::SessionDebugLog,
    session_events::EventSink,
    session_plan::{PlanWriter, SessionPlan},
    store::SessionDatabase,
    tools::{
        Answerer, ApprovalGate, MemoryTool, OutputFiles, OutputRecorder, PathWriteLocks,
        ProjectGrantStore, QuestionAsker, Reviewer, ToolPolicy, ToolRegistry, tasks::TaskRegistry,
    },
};

use super::{
    context::LiveContexts,
    execution_backend::{SandboxHandle, build_child_assembly, build_execution_backend},
    interrupt::InterruptSignal,
    plan_updates::PlanUpdates,
    request_assembly::SessionContextCache,
    tool_wiring::{
        register_deep_research_tool, register_delegation_tools, register_extension_tools,
        register_primary_tools, register_workspace_tools,
    },
};

pub struct ExtensionRequest {
    pub home: PathBuf,
    pub explicit_paths: Vec<PathBuf>,
    pub trust: Arc<dyn TrustDecider>,
}

pub struct SessionCapabilities {
    pub provider: Arc<dyn Provider>,
    pub reviewer: Arc<dyn Reviewer>,
    pub answerer: Arc<dyn Answerer>,
    pub asker: Arc<dyn QuestionAsker>,
    pub tools: ToolRegistry,
    pub extensions: Option<ExtensionRequest>,
    pub current_dir: Option<PathBuf>,
    pub events: Arc<dyn EventSink>,
    pub model: String,
    pub thinking: f64,
    pub configuration: SharedConfiguration,
    pub catalog: CatalogStore,
    pub apply_provider: Option<Arc<dyn Provider>>,
    pub apply_model: Option<String>,
    pub provider_factory: Option<ProviderFactory>,
}

pub(crate) struct ChildContext {
    pub agent_prompt: String,
    pub policy: ToolPolicy,
    pub allowed_tools: &'static [&'static str],
    pub parent_usage: RequestUsages,
    #[cfg(feature = "sandbox")]
    pub sandbox: Arc<crate::sandbox::SessionSandbox>,
}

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
    pub(super) provider: Arc<SwappableProvider>,
    pub(super) model: Arc<RwLock<String>>,
    pub(super) thinking: AtomicU64,
    pub(super) tools: ToolRegistry,
    pub(super) deep_research_tools: Arc<ToolRegistry>,
    pub(super) tasks: Arc<TaskRegistry>,
    pub(super) approval: Arc<ApprovalGate>,
    pub(super) events: Arc<dyn EventSink>,
    pub(super) interrupt_signal: Arc<InterruptSignal>,
    pub(super) turn_active: Arc<AtomicBool>,
    pub(super) pending_compaction: Arc<Mutex<Option<Option<String>>>>,
    pub(super) pending_subtask: Arc<Mutex<Option<super::subtask::SubtaskRequest>>>,
    pub(super) provider_factory: Option<ProviderFactory>,
    pub(super) extensions: Arc<LoadedExtensions>,
    pub(super) owns_extensions: bool,
    pub(super) configuration: SharedConfiguration,
    pub(super) children: Option<Arc<ChildRegistry>>,
    pub(super) child_prompt: Option<String>,
    pub(super) parent_usage: Option<RequestUsages>,
    pub(super) workspace_root: PathBuf,
    pub(super) current_dir: Option<PathBuf>,
    pub(super) extension_home: Option<PathBuf>,
    pub(super) session_id: String,
    pub(super) debug_log: Arc<SessionDebugLog>,
    pub(super) session_started: AtomicBool,
    pub(super) context_cache: SessionContextCache,
    pub(super) extra_system_sections: Vec<String>,
    pub(super) sandbox: SandboxHandle,
    pub(super) mcp_manager: Option<Arc<crate::mcp::McpClientManager>>,
    pub(super) mcp_active: bool,
    pub(super) mcp_trust: Arc<dyn TrustDecider>,
}

impl SessionEngine {
    pub(crate) fn attach_mcp(
        &mut self,
        manager: Option<Arc<crate::mcp::McpClientManager>>,
        active: bool,
    ) {
        self.mcp_manager = manager.clone();
        self.mcp_active = active && manager.is_some();
        if self.child_prompt.is_none()
            && self.mcp_active
            && let Some(manager) = manager
        {
            super::tool_wiring::register_mcp_tools(
                &mut self.tools,
                manager,
                &self.configuration,
                Arc::clone(&self.mcp_trust),
                &self.workspace_root,
                &self.session_id,
            );
        }
    }

    pub(super) fn thinking_value(&self) -> f64 {
        f64::from_bits(self.thinking.load(Ordering::Relaxed))
    }

    pub(super) fn set_thinking_value(&self, value: f64) {
        self.thinking.store(value.to_bits(), Ordering::Relaxed);
    }

pub(crate) struct SessionAssembleRequest {
    pub(crate) workspace_root: PathBuf,
    pub(crate) database: SessionDatabase,
    pub(crate) ownership: Arc<SessionOwnership>,
    pub(crate) capabilities: SessionCapabilities,
    pub(crate) project_grants: ProjectGrantStore,
    pub(crate) extensions: Arc<LoadedExtensions>,
    pub(crate) owns_extensions: bool,
    pub(crate) extension_credentials: Option<CredentialStore>,
    pub(crate) interrupt_signal: Arc<InterruptSignal>,
    pub(crate) child_openers: Option<ChildDatabaseOpeners>,
}

impl SessionEngine {
    pub(crate) fn assemble(request: SessionAssembleRequest) -> Self {
        Self::assemble_inner(request, None, ToolPolicy::Normal)
    }

    pub(crate) fn assemble_headless(
        request: SessionAssembleRequest,
        allow_mutations: bool,
    ) -> Self {
        Self::assemble_inner(request, None, ToolPolicy::Headless { allow_mutations })
    }

    pub(crate) fn assemble_child(request: SessionAssembleRequest, child: ChildContext) -> Self {
        let policy = child.policy;
        Self::assemble_inner(request, Some(child), policy)
    }

    fn assemble_inner(
        request: SessionAssembleRequest,
        child: Option<ChildContext>,
        policy: ToolPolicy,
    ) -> Self {
        let SessionAssembleRequest {
            workspace_root,
            database,
            ownership,
            capabilities,
            project_grants,
            extensions,
            owns_extensions,
            extension_credentials,
            interrupt_signal,
            child_openers,
        } = request;
        let SessionCapabilities {
            provider,
            reviewer,
            answerer,
            asker,
            mut tools,
            extensions: extension_request,
            current_dir,
            events,
            model,
            thinking,
            configuration,
            catalog,
            apply_provider,
            apply_model,
            provider_factory,
        } = capabilities;
        let mcp_trust: Arc<dyn TrustDecider> = extension_request
            .as_ref()
            .map(|request| Arc::clone(&request.trust))
            .unwrap_or_else(crate::mcp::default_trust_decider);
        let extension_home = extension_request
            .as_ref()
            .map(|request| request.home.clone());
        let session_id = database.id().as_str().to_owned();
        let debug_log = SessionDebugLog::new(&workspace_root, &session_id, configuration.clone());
        debug_log.set_event_sink(Arc::clone(&events));
        let plan = SessionPlan::new(&database);
        let plan_writer: Arc<dyn PlanWriter> =
            Arc::new(PlanUpdates::new(plan.clone(), Arc::clone(&events)));
        let memory = ProjectMemory::new(&workspace_root);
        if child.is_some() {
            tools.register(Arc::new(MemoryTool::read_only(
                memory.clone(),
                &workspace_root,
                &session_id,
            )));
        } else {
            register_primary_tools(
                &mut tools,
                PrimaryToolsRequest {
                    workspace_root: &workspace_root,
                    current_dir: current_dir.as_ref(),
                    extension_home: extension_home.as_ref(),
                    session_id: &session_id,
                    plan_writer: &plan_writer,
                    asker: &asker,
                    memory: &memory,
                    events: &events,
                },
            );
        }
        let provider = Arc::new(SwappableProvider::new(provider));
        let write_locks = PathWriteLocks::new();
        let model_lock = Arc::new(RwLock::new(model));
        let provider_object: Arc<dyn Provider> = provider.clone();
        let backend = build_execution_backend(ExecutionBackendRequest {
            workspace_root: &workspace_root,
            session_id: &session_id,
            database: &database,
            project_grants: &project_grants,
            configuration: &configuration,
            debug_log: &debug_log,
            child: child.as_ref(),
        });
        let tasks = Arc::new(
            TaskRegistry::new(
                &database,
                &workspace_root,
                &session_id,
                backend.bash_executor,
                Arc::clone(&events),
                configuration.clone(),
            )
            .with_debug_log(Arc::clone(&debug_log)),
        );
        register_workspace_tools(
            &mut tools,
            WorkspaceToolsRequest {
                child: child.as_ref(),
                workspace_root: &workspace_root,
                session_id: &session_id,
                configuration: &configuration,
                tasks: &tasks,
                file_access: &backend.file_access,
                write_locks: &write_locks,
                provider: &provider_object,
                model: &model_lock,
                apply_provider,
                apply_model,
                thinking,
                debug_log: &debug_log,
            },
        );
        if child.is_none() {
            register_extension_tools(
                &mut tools,
                ExtensionToolsRequest {
                    extensions: &extensions,
                    workspace_root: &workspace_root,
                    session_id: &session_id,
                    write_locks: &write_locks,
                    configuration: &configuration,
                    extension_credentials: extension_credentials.as_ref(),
                    events: &events,
                },
            );
        }
        let approval = Arc::new(
            ApprovalGate::new(&workspace_root, &database, project_grants.clone())
                .with_reviewer(Arc::clone(&reviewer))
                .with_answerer(Arc::clone(&answerer))
                .with_configuration(configuration.clone())
                .with_debug_log(Arc::clone(&debug_log))
                .with_policy(policy),
        );
        let children = match (&child, &provider_factory, child_openers) {
            (None, Some(factory), Some(openers)) => {
                let assembly = build_child_assembly(ChildAssemblyRequest {
                    workspace_root: &workspace_root,
                    database: &database,
                    configuration: &configuration,
                    factory,
                    catalog: &catalog,
                    reviewer: &reviewer,
                    answerer: &answerer,
                    project_grants: &project_grants,
                    extensions: &extensions.extensions,
                    events: &events,
                    thinking,
                    openers,
                    sandbox: &backend.sandbox,
                });
                Some(Arc::new(ChildRegistry::with_debug_log(
                    &database,
                    assembly,
                    Arc::clone(&debug_log),
                )))
            }
            _ => None,
        };
        if let (Some(children), Some(factory)) = (&children, &provider_factory) {
            register_delegation_tools(
                &mut tools,
                DelegationToolsRequest {
                    children,
                    factory,
                    configuration: &configuration,
                    catalog: &catalog,
                    database: &database,
                    events: &events,
                },
            );
        }
        let deep_research_tools = Arc::new(tools.clone());
        let usage_store = RequestUsages::new(&database);
        if child.is_none() {
            register_deep_research_tool(
                &mut tools,
                DeepResearchToolRequest {
                    workspace_root: &workspace_root,
                    database: &database,
                    provider: &provider_object,
                    model_lock: &model_lock,
                    thinking,
                    provider_factory: provider_factory.as_ref(),
                    configuration: &configuration,
                    deep_research_tools: &deep_research_tools,
                    events: &events,
                    usage_store: &usage_store,
                },
            );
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
            thinking: AtomicU64::new(thinking.to_bits()),
            tools,
            deep_research_tools,
            tasks,
            events,
            interrupt_signal,
            turn_active: Arc::new(AtomicBool::new(false)),
            pending_compaction: Arc::new(Mutex::new(None)),
            pending_subtask: Arc::new(Mutex::new(None)),
            provider_factory,
            extensions,
            owns_extensions,
            configuration,
            children,
            child_prompt: child.as_ref().map(|child| child.agent_prompt.clone()),
            parent_usage: child.map(|child| child.parent_usage),
            workspace_root,
            current_dir,
            extension_home,
            session_id,
            debug_log,
            session_started: AtomicBool::new(false),
            context_cache: SessionContextCache::new(),
            extra_system_sections: Vec::new(),
            sandbox: backend.sandbox,
            mcp_manager: None,
            mcp_active: false,
            mcp_trust,
        }
    }
}
