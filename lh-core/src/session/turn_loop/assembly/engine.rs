use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use crate::{
    configuration::SharedConfiguration,
    dynamic_workflows::{ActiveDynamicWorkflows, SavedScripts},
    entry_tree::EntryTree,
    extensions::{LoadedExtensions, TrustDecider, manifest::TrustStore},
    input_admission::InputAdmission,
    provider::{CredentialStore, Provider, ProviderFactory, SwappableProvider},
    session::{ChildDatabaseOpeners, ChildRegistry, RequestUsages, Session, SessionOwnership},
    session_debug_log::SessionDebugLog,
    session_events::EventSink,
    session_plan::{PlanWriter, SessionPlan},
    store::SessionDatabase,
    tools::{
        Answerer, ApprovalGate, LongCommands, OutputFiles, OutputRecorder, PathWriteLocks,
        ProjectGrantStore, QuestionAsker, Reviewer, ToolPolicy, ToolRegistry, tasks::TaskRegistry,
    },
};

use crate::session::turn_loop::{
    context::LiveContexts,
    context_cache::SessionContextCache,
    execution_backend::{
        ChildBuildContext, ExecutionBackendRequest, SandboxHandle, build_children,
        build_execution_backend,
    },
    interrupt::InterruptSignal,
    plan_updates::PlanUpdates,
    tool_wiring::{ToolWiringContext, wire_tools},
};

pub struct ExtensionRequest {
    pub home: PathBuf,
    pub explicit_paths: Vec<PathBuf>,
    pub trust: Arc<dyn TrustDecider>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NativeDelegation {
    #[default]
    Enabled,
    Disabled,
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
    pub apply_provider: Option<Arc<dyn Provider>>,
    pub apply_model: Option<String>,
    pub provider_factory: Option<ProviderFactory>,
    pub native_delegation: NativeDelegation,
    pub long_commands: LongCommands,
}

pub(crate) struct ChildContext {
    pub agent_prompt: String,
    pub policy: ToolPolicy,
    pub allowed_tools: &'static [&'static str],
    pub parent_usage: RequestUsages,
    #[cfg(feature = "sandbox")]
    pub sandbox: Arc<crate::sandbox::SessionSandbox>,
}

pub(crate) struct SessionEngine {
    pub(in crate::session::turn_loop) session: Session,
    pub(in crate::session::turn_loop) database: SessionDatabase,
    pub(in crate::session::turn_loop) entry_tree: EntryTree,
    pub(in crate::session::turn_loop) input_admission: InputAdmission,
    pub(in crate::session::turn_loop) live_contexts: LiveContexts,
    pub(in crate::session::turn_loop) output_recorder: OutputRecorder,
    pub(in crate::session::turn_loop) output_files: OutputFiles,
    pub(in crate::session::turn_loop) usage: RequestUsages,
    pub(in crate::session::turn_loop) plan: SessionPlan,
    pub(in crate::session::turn_loop) plan_writer: Arc<dyn PlanWriter>,
    pub(in crate::session::turn_loop) ownership: Arc<SessionOwnership>,
    pub(in crate::session::turn_loop) provider: Arc<SwappableProvider>,
    pub(in crate::session::turn_loop) model: Arc<RwLock<String>>,
    pub(in crate::session::turn_loop) thinking: AtomicU64,
    pub(in crate::session::turn_loop) tools: ToolRegistry,
    pub(in crate::session::turn_loop) tasks: Arc<TaskRegistry>,
    pub(in crate::session::turn_loop) approval: Arc<ApprovalGate>,
    pub(in crate::session::turn_loop) events: Arc<dyn EventSink>,
    pub(in crate::session::turn_loop) interrupt_signal: Arc<InterruptSignal>,
    pub(in crate::session::turn_loop) turn_active: Arc<AtomicBool>,
    pub(in crate::session::turn_loop) pending_compaction: Arc<Mutex<Option<Option<String>>>>,
    pub(in crate::session::turn_loop) waiting_subtasks:
        Mutex<VecDeque<crate::session::turn_loop::subtask::SubtaskRequest>>,
    pub(in crate::session::turn_loop) provider_factory: Option<ProviderFactory>,
    pub(in crate::session::turn_loop) extensions: Arc<LoadedExtensions>,
    pub(in crate::session::turn_loop) owns_mcp_manager: bool,
    pub(in crate::session::turn_loop) configuration: SharedConfiguration,
    pub(in crate::session::turn_loop) children: Option<Arc<ChildRegistry>>,
    pub(in crate::session::turn_loop) active_dynamic_workflows: Arc<ActiveDynamicWorkflows>,
    pub(in crate::session::turn_loop) child_prompt: Option<String>,
    pub(in crate::session::turn_loop) parent_usage: Option<RequestUsages>,
    pub(in crate::session::turn_loop) workspace_root: PathBuf,
    pub(in crate::session::turn_loop) current_dir: Option<PathBuf>,
    pub(in crate::session::turn_loop) extension_home: Option<PathBuf>,
    pub(in crate::session::turn_loop) session_id: String,
    pub(in crate::session::turn_loop) debug_log: Arc<SessionDebugLog>,
    pub(in crate::session::turn_loop) session_started: AtomicBool,
    pub(in crate::session::turn_loop) context_cache: SessionContextCache,
    pub(in crate::session::turn_loop) extra_system_sections: Vec<String>,
    pub(in crate::session::turn_loop) sandbox: SandboxHandle,
    pub(in crate::session::turn_loop) mcp_manager: Option<Arc<crate::mcp::McpClientManager>>,
    pub(in crate::session::turn_loop) mcp_active: bool,
    pub(in crate::session::turn_loop) mcp_trust: Arc<dyn TrustDecider>,
}

impl SessionEngine {
    pub(crate) fn attach_mcp(
        &mut self,
        manager: Option<Arc<crate::mcp::McpClientManager>>,
        active: bool,
    ) {
        self.mcp_manager.clone_from(&manager);
        self.mcp_active = active && manager.is_some();
        if self.child_prompt.is_none()
            && self.mcp_active
            && let Some(manager) = manager
        {
            let setup = crate::mcp::McpToolSetup {
                manager,
                configuration: self.configuration.clone(),
                trust: Arc::clone(&self.mcp_trust),
                workspace_root: self.workspace_root.clone(),
                session_id: self.session_id.clone(),
            };
            for tool in crate::mcp::mcp_tools(setup) {
                self.tools.register(tool);
            }
        }
    }

    pub(in crate::session::turn_loop) fn thinking_value(&self) -> f64 {
        f64::from_bits(self.thinking.load(Ordering::Relaxed))
    }

    pub(in crate::session::turn_loop) fn set_thinking_value(&self, value: f64) {
        self.thinking.store(value.to_bits(), Ordering::Relaxed);
    }
}

pub(crate) struct SessionAssembleRequest {
    pub(crate) workspace_root: PathBuf,
    pub(crate) database: SessionDatabase,
    pub(crate) ownership: Arc<SessionOwnership>,
    pub(crate) capabilities: SessionCapabilities,
    pub(crate) project_grants: ProjectGrantStore,
    pub(crate) project_trust: Option<TrustStore>,
    pub(crate) extensions: Arc<LoadedExtensions>,
    pub(crate) owns_mcp_manager: bool,
    pub(crate) extension_credentials: Option<CredentialStore>,
    pub(crate) mcp_manager: Option<Arc<crate::mcp::McpClientManager>>,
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
        mut request: SessionAssembleRequest,
        child: Option<ChildContext>,
        policy: ToolPolicy,
    ) -> Self {
        let parts = assemble_runtime_parts(&mut request, child.as_ref(), policy);
        let SessionAssembleRequest {
            workspace_root,
            database,
            ownership,
            capabilities,
            extensions,
            owns_mcp_manager,
            interrupt_signal,
            ..
        } = request;
        let SessionCapabilities {
            tools,
            extensions: extension_request,
            current_dir,
            events,
            thinking,
            configuration,
            provider_factory,
            ..
        } = capabilities;
        let mcp_trust = trust_decider(extension_request.as_ref());
        let extension_home = extension_request.as_ref().map(|req| req.home.clone());
        Self {
            session: Session::new(&database),
            database: database.clone(),
            entry_tree: EntryTree::new(&database),
            input_admission: InputAdmission::new(&database),
            live_contexts: LiveContexts::new(&database),
            output_recorder: OutputRecorder::new(&database),
            output_files: OutputFiles::new(&database),
            usage: parts.usage_store,
            plan: parts.plan,
            plan_writer: parts.plan_writer,
            approval: parts.approval,
            ownership,
            provider: parts.provider,
            model: parts.model_lock,
            thinking: AtomicU64::new(thinking.to_bits()),
            tools,
            tasks: parts.tasks,
            events,
            interrupt_signal,
            turn_active: Arc::new(AtomicBool::new(false)),
            pending_compaction: Arc::new(Mutex::new(None)),
            waiting_subtasks: Mutex::default(),
            provider_factory,
            extensions,
            owns_mcp_manager,
            configuration,
            children: parts.children,
            active_dynamic_workflows: parts.active_dynamic_workflows,
            child_prompt: child.as_ref().map(|child| child.agent_prompt.clone()),
            parent_usage: child.map(|child| child.parent_usage),
            workspace_root,
            current_dir,
            extension_home,
            session_id: parts.session_id,
            debug_log: parts.debug_log,
            session_started: AtomicBool::new(false),
            context_cache: SessionContextCache::default(),
            extra_system_sections: Vec::new(),
            sandbox: parts.sandbox,
            mcp_manager: None,
            mcp_active: false,
            mcp_trust,
        }
    }
}

fn trust_decider(request: Option<&ExtensionRequest>) -> Arc<dyn TrustDecider> {
    request.map_or_else(crate::mcp::default_trust_decider, |request| {
        Arc::clone(&request.trust)
    })
}

struct RuntimeParts {
    session_id: String,
    debug_log: Arc<SessionDebugLog>,
    plan: SessionPlan,
    plan_writer: Arc<dyn PlanWriter>,
    provider: Arc<SwappableProvider>,
    model_lock: Arc<RwLock<String>>,
    tasks: Arc<TaskRegistry>,
    usage_store: RequestUsages,
    approval: Arc<ApprovalGate>,
    children: Option<Arc<ChildRegistry>>,
    active_dynamic_workflows: Arc<ActiveDynamicWorkflows>,
    sandbox: SandboxHandle,
}

fn assemble_runtime_parts(
    request: &mut SessionAssembleRequest,
    child: Option<&ChildContext>,
    policy: ToolPolicy,
) -> RuntimeParts {
    let session_id = request.database.id().as_str().to_owned();
    let debug_log = SessionDebugLog::new(
        &request.workspace_root,
        &session_id,
        request.capabilities.configuration.clone(),
    );
    debug_log.set_event_sink(Arc::clone(&request.capabilities.events));
    let plan = SessionPlan::new(&request.database);
    let plan_writer: Arc<dyn PlanWriter> = Arc::new(PlanUpdates::new(
        plan.clone(),
        Arc::clone(&request.capabilities.events),
    ));
    let provider = Arc::new(SwappableProvider::new(Arc::clone(
        &request.capabilities.provider,
    )));
    let model_lock = Arc::new(RwLock::new(request.capabilities.model.clone()));
    let backend = build_execution_backend(&ExecutionBackendRequest {
        workspace_root: &request.workspace_root,
        session_id: &session_id,
        database: &request.database,
        project_grants: &request.project_grants,
        configuration: &request.capabilities.configuration,
        debug_log: &debug_log,
        child,
    });
    let tasks = Arc::new(
        TaskRegistry::new(
            &request.database,
            &request.workspace_root,
            &session_id,
            backend.bash_executor,
            Arc::clone(&request.capabilities.events),
            request.capabilities.configuration.clone(),
        )
        .with_debug_log(Arc::clone(&debug_log)),
    );
    let usage_store = RequestUsages::new(&request.database);
    let approval = Arc::new(
        ApprovalGate::new(
            &request.workspace_root,
            &request.database,
            request.project_grants.clone(),
        )
        .with_reviewer(Arc::clone(&request.capabilities.reviewer))
        .with_answerer(Arc::clone(&request.capabilities.answerer))
        .with_configuration(request.capabilities.configuration.clone())
        .with_debug_log(Arc::clone(&debug_log))
        .with_events(Arc::clone(&request.capabilities.events))
        .with_policy(policy),
    );
    let children = assemble_children(request, child, &backend.sandbox, &debug_log);
    let active_dynamic_workflows = Arc::default();
    assemble_tools(
        request,
        &ToolAssemblyInputs {
            child,
            session_id: &session_id,
            plan_writer: &plan_writer,
            tasks: &tasks,
            file_access: &backend.file_access,
            provider: &(Arc::clone(&provider) as Arc<dyn Provider>),
            model_lock: &model_lock,
            debug_log: &debug_log,
            children: children.as_ref(),
            active_dynamic_workflows: &active_dynamic_workflows,
        },
    );
    RuntimeParts {
        session_id,
        debug_log,
        plan,
        plan_writer,
        provider,
        model_lock,
        tasks,
        usage_store,
        approval,
        children,
        active_dynamic_workflows,
        sandbox: backend.sandbox,
    }
}

fn assemble_children(
    request: &mut SessionAssembleRequest,
    child: Option<&ChildContext>,
    sandbox: &SandboxHandle,
    debug_log: &Arc<SessionDebugLog>,
) -> Option<Arc<ChildRegistry>> {
    let caps = &request.capabilities;
    if caps.native_delegation == NativeDelegation::Disabled {
        return None;
    }
    build_children(
        child,
        caps.provider_factory.as_ref(),
        request.child_openers.take(),
        &ChildBuildContext {
            workspace_root: &request.workspace_root,
            database: &request.database,
            configuration: &caps.configuration,
            reviewer: &caps.reviewer,
            answerer: &caps.answerer,
            project_grants: &request.project_grants,
            extensions: &request.extensions.extensions,
            events: &caps.events,
            thinking: caps.thinking,
            sandbox,
            debug_log,
        },
    )
}

struct ToolAssemblyInputs<'a> {
    child: Option<&'a ChildContext>,
    session_id: &'a str,
    plan_writer: &'a Arc<dyn PlanWriter>,
    tasks: &'a Arc<TaskRegistry>,
    file_access: &'a Arc<dyn crate::tools::FileAccess>,
    provider: &'a Arc<dyn Provider>,
    model_lock: &'a Arc<RwLock<String>>,
    debug_log: &'a Arc<SessionDebugLog>,
    children: Option<&'a Arc<ChildRegistry>>,
    active_dynamic_workflows: &'a Arc<ActiveDynamicWorkflows>,
}

fn assemble_tools(request: &mut SessionAssembleRequest, inputs: &ToolAssemblyInputs<'_>) {
    let caps = &mut request.capabilities;
    let extension_home = caps.extensions.as_ref().map(|req| req.home.clone());
    let saved_scripts = SavedScripts {
        workspace_root: request.workspace_root.clone(),
        home: extension_home.clone(),
        trust_store: request.project_trust.take(),
        trust_decider: trust_decider(caps.extensions.as_ref()),
    };
    let write_locks = PathWriteLocks::new();
    let apply_provider = caps.apply_provider.take();
    let apply_model = caps.apply_model.take();
    wire_tools(
        &mut caps.tools,
        ToolWiringContext {
            child: inputs.child,
            workspace_root: &request.workspace_root,
            current_dir: caps.current_dir.as_ref(),
            extension_home: extension_home.as_ref(),
            session_id: inputs.session_id,
            database: &request.database,
            plan_writer: inputs.plan_writer,
            asker: &caps.asker,
            configuration: &caps.configuration,
            tasks: inputs.tasks,
            file_access: inputs.file_access,
            write_locks: &write_locks,
            provider: inputs.provider,
            model_lock: inputs.model_lock,
            apply_provider,
            apply_model,
            thinking: caps.thinking,
            long_commands: caps.long_commands,
            debug_log: inputs.debug_log,
            extensions: &request.extensions,
            extension_credentials: request.extension_credentials.as_ref(),
            mcp_manager: request.mcp_manager.as_ref(),
            events: &caps.events,
            children: inputs.children,
            active_dynamic_workflows: inputs.active_dynamic_workflows,
            provider_factory: caps.provider_factory.as_ref(),
            saved_scripts,
        },
    );
}
