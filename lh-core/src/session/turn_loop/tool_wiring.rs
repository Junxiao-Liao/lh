use std::{
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};

use crate::{
    configuration::SharedConfiguration,
    deep_research::DeepResearchUsageRecorder,
    extensions::{LoadedExtensions, capability::ExtensionTool},
    project_memory::ProjectMemory,
    provider::{CatalogStore, CredentialStore, Provider, ProviderFactory, Usage},
    session::{ChildRegistry, RequestUsages},
    session_debug_log::SessionDebugLog,
    session_events::{EventSink, SessionEvent},
    session_plan::PlanWriter,
    skills::discover as discover_skills,
    store::{SessionDatabase, TimestampMs},
    tools::{
        AskTool, BashTool, EditSnapshots, EditTool, FileAccess, FullReads, MemoryTool,
        PathWriteLocks, PlanTool, QuestionAsker, ReadTool, SkillTool, ToolRegistry, WriteTool,
        tasks::TaskRegistry,
    },
};

use super::engine::ChildContext;

#[allow(clippy::too_many_arguments)]
pub(super) fn register_primary_tools(
    tools: &mut ToolRegistry,
    workspace_root: &Path,
    current_dir: Option<&PathBuf>,
    extension_home: Option<&PathBuf>,
    session_id: &str,
    plan_writer: &Arc<dyn PlanWriter>,
    asker: &Arc<dyn QuestionAsker>,
    memory: &ProjectMemory,
    events: &Arc<dyn EventSink>,
) {
    tools.register(Arc::new(PlanTool::new(Arc::clone(plan_writer))));
    if asker.supports_questions() {
        tools.register(Arc::new(AskTool::new(Arc::clone(asker))));
    }
    tools.register(Arc::new(MemoryTool::new(
        memory.clone(),
        workspace_root,
        session_id,
    )));
    tools.register(Arc::new(SkillTool::new(
        workspace_root.to_path_buf(),
        current_dir.cloned(),
        extension_home.cloned(),
    )));
    for diagnostic in discover_skills(
        workspace_root,
        current_dir.map(PathBuf::as_path),
        extension_home.map(PathBuf::as_path),
    )
    .diagnostics
    {
        events.emit(SessionEvent::SystemNotice {
            message: format!("{}: {}", diagnostic.path.display(), diagnostic.detail),
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn register_workspace_tools(
    tools: &mut ToolRegistry,
    child: Option<&ChildContext>,
    workspace_root: &Path,
    session_id: &str,
    configuration: &SharedConfiguration,
    tasks: &Arc<TaskRegistry>,
    file_access: &Arc<dyn FileAccess>,
    write_locks: &PathWriteLocks,
    provider: &Arc<dyn Provider>,
    model: &Arc<RwLock<String>>,
    apply_provider: Option<Arc<dyn Provider>>,
    apply_model: Option<String>,
    thinking: f64,
    debug_log: &Arc<SessionDebugLog>,
) {
    let allowed = |name: &str| match child {
        Some(child) => child.allowed_tools.contains(&name),
        None => true,
    };
    let full_reads = FullReads::new();
    let snapshots = EditSnapshots::new();
    if allowed("bash") {
        tools.register(Arc::new(BashTool::new(workspace_root, Arc::clone(tasks))));
    }
    if allowed("read") {
        tools.register(Arc::new(ReadTool::new(
            workspace_root,
            session_id,
            configuration.clone(),
            full_reads.clone(),
            snapshots.clone(),
            Arc::clone(file_access),
        )));
    }
    if allowed("edit") {
        let apply_model = apply_model
            .map(|fixed| Arc::new(RwLock::new(fixed)))
            .unwrap_or_else(|| Arc::clone(model));
        tools.register(Arc::new(
            EditTool::new(
                workspace_root,
                session_id,
                configuration.clone(),
                full_reads.clone(),
                write_locks.clone(),
                snapshots.clone(),
                apply_provider.unwrap_or_else(|| Arc::clone(provider)),
                apply_model,
                Arc::clone(file_access),
            )
            .with_thinking(thinking)
            .with_debug_log(Arc::clone(debug_log)),
        ));
    }
    if allowed("write") {
        tools.register(Arc::new(WriteTool::new(
            workspace_root,
            session_id,
            full_reads,
            write_locks.clone(),
            snapshots,
            Arc::clone(file_access),
        )));
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn register_extension_tools(
    tools: &mut ToolRegistry,
    extensions: &LoadedExtensions,
    workspace_root: &Path,
    session_id: &str,
    write_locks: &PathWriteLocks,
    configuration: &SharedConfiguration,
    extension_credentials: Option<&CredentialStore>,
    events: &Arc<dyn EventSink>,
) {
    for extension in &extensions.extensions {
        if !extension.enabled || extension.name == "mcp" {
            continue;
        }
        if let Some(scripted) = &extension.scripted {
            for tool in &scripted.tools {
                tools.register(Arc::new(
                    ExtensionTool::new(
                        extension.name.clone(),
                        Arc::clone(&scripted.runtime),
                        tool.clone(),
                        scripted.declared.clone(),
                        extension.config_keys.clone(),
                        extension.secrets.clone(),
                        workspace_root.to_path_buf(),
                        session_id.to_owned(),
                        write_locks.clone(),
                        Some(configuration.clone()),
                        extension_credentials.cloned(),
                    )
                    .with_role_priority(extension.role_priority.unwrap_or(0))
                    .with_events(Arc::clone(events)),
                ));
            }
        }
    }
    for error in &extensions.errors {
        events.emit(SessionEvent::SystemNotice {
            message: error.to_string(),
        });
    }
}

pub(super) fn register_mcp_tools(
    tools: &mut ToolRegistry,
    manager: Arc<crate::mcp::McpClientManager>,
    configuration: &SharedConfiguration,
    trust: Arc<dyn crate::extensions::TrustDecider>,
    workspace_root: &Path,
    session_id: &str,
) {
    tools.register(Arc::new(crate::mcp::McpSearchTool::new(
        Arc::clone(&manager),
        configuration.clone(),
        Arc::clone(&trust),
    )));
    tools.register(Arc::new(crate::mcp::McpCallTool::new(
        Arc::clone(&manager),
        configuration.clone(),
        Arc::clone(&trust),
        workspace_root.to_path_buf(),
        session_id.to_owned(),
    )));
    tools.register(Arc::new(crate::mcp::McpRunTool::new(
        manager,
        configuration.clone(),
        trust,
    )));
}

#[allow(clippy::too_many_arguments)]
pub(super) fn register_delegation_tools(
    tools: &mut ToolRegistry,
    children: &Arc<ChildRegistry>,
    factory: &ProviderFactory,
    configuration: &SharedConfiguration,
    catalog: &CatalogStore,
    database: &SessionDatabase,
    events: &Arc<dyn EventSink>,
) {
    let spawner = Arc::clone(children) as Arc<dyn crate::agents::ChildSpawner>;
    tools.register(Arc::new(crate::agents::SubagentTool::new(
        Arc::clone(&spawner),
        configuration.clone(),
        catalog.clone(),
        factory.providers().clone(),
    )));
    tools.register(Arc::new(
        crate::dynamic_workflows::DynamicWorkflowTool::new(
            spawner,
            configuration.clone(),
            catalog.clone(),
            factory.providers().clone(),
            database.clone(),
            Arc::clone(events),
        ),
    ));
}

#[allow(clippy::too_many_arguments)]
pub(super) fn register_deep_research_tool(
    tools: &mut ToolRegistry,
    workspace_root: &Path,
    database: &SessionDatabase,
    provider: &Arc<dyn Provider>,
    model_lock: &Arc<RwLock<String>>,
    thinking: f64,
    provider_factory: Option<&ProviderFactory>,
    configuration: &SharedConfiguration,
    deep_research_tools: &Arc<ToolRegistry>,
    events: &Arc<dyn EventSink>,
    usage_store: &RequestUsages,
) {
    let usage_recorder: Arc<dyn DeepResearchUsageRecorder> =
        Arc::new(SessionDeepResearchUsageRecorder::new(usage_store.clone()));
    tools.register(Arc::new(crate::deep_research::DeepResearchTool::new(
        workspace_root.to_path_buf(),
        database.id().clone(),
        Arc::clone(provider),
        Arc::clone(model_lock),
        thinking,
        provider_factory.cloned(),
        configuration.clone(),
        Arc::clone(deep_research_tools),
        Arc::clone(events),
        Some(usage_recorder),
    )));
}

pub(super) struct SessionDeepResearchUsageRecorder {
    usage: RequestUsages,
}

impl SessionDeepResearchUsageRecorder {
    pub(super) fn new(usage: RequestUsages) -> Self {
        Self { usage }
    }
}

#[async_trait::async_trait]
impl DeepResearchUsageRecorder for SessionDeepResearchUsageRecorder {
    async fn record(&self, model: &str, usage: Option<Usage>, duration_ms: u64, now: TimestampMs) {
        let _ = self
            .usage
            .record(
                crate::session_events::RequestKind::DeepResearch,
                model,
                None,
                usage,
                duration_ms,
                now,
            )
            .await;
    }
}
