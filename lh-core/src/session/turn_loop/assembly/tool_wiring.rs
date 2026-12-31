use std::{
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};

use crate::{
    configuration::SharedConfiguration,
    dynamic_workflows::{ActiveDynamicWorkflows, DynamicWorkflowTool, SavedScripts},
    extensions::{
        LoadedExtensions,
        capability::{ExtensionTool, ExtensionToolSpec},
    },
    provider::{CredentialStore, Provider, ProviderFactory},
    session::ChildRegistry,
    session_debug_log::SessionDebugLog,
    session_events::{EventSink, SessionEvent},
    session_goal::SessionGoals,
    session_plan::PlanWriter,
    skills::discover as discover_skills,
    store::SessionDatabase,
    tools::{
        AskTool, BashTool, EditSnapshots, EditTool, FileAccess, GetGoalTool, LongCommands,
        PathWriteLocks, PlanTool, QuestionAsker, ReadCoverage, ReadTool, SkillTool, ToolRegistry,
        UpdateGoalTool, WriteTool, tasks::TaskRegistry,
    },
};

use crate::session::turn_loop::engine::ChildContext;

pub(in crate::session::turn_loop) struct PrimaryToolsRequest<'a> {
    pub workspace_root: &'a Path,
    pub current_dir: Option<&'a PathBuf>,
    pub extension_home: Option<&'a PathBuf>,
    pub database: &'a SessionDatabase,
    pub plan_writer: &'a Arc<dyn PlanWriter>,
    pub asker: &'a Arc<dyn QuestionAsker>,
    pub configuration: &'a SharedConfiguration,
    pub events: &'a Arc<dyn EventSink>,
}

pub(in crate::session::turn_loop) fn register_primary_tools(
    tools: &mut ToolRegistry,
    request: &PrimaryToolsRequest<'_>,
) {
    let PrimaryToolsRequest {
        workspace_root,
        current_dir,
        extension_home,
        database,
        plan_writer,
        asker,
        configuration,
        events,
    } = *request;
    tools.register(Arc::new(PlanTool::new(Arc::clone(plan_writer))));
    let goals = SessionGoals::new(database);
    tools.register(Arc::new(GetGoalTool::new(goals.clone())));
    tools.register(Arc::new(UpdateGoalTool::new(
        goals,
        configuration.clone(),
        Arc::clone(events),
    )));
    if asker.supports_questions() {
        tools.register(Arc::new(AskTool::new(Arc::clone(asker))));
    }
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

pub(in crate::session::turn_loop) struct WorkspaceToolsRequest<'a> {
    pub child: Option<&'a ChildContext>,
    pub workspace_root: &'a Path,
    pub session_id: &'a str,
    pub configuration: &'a SharedConfiguration,
    pub tasks: &'a Arc<TaskRegistry>,
    pub file_access: &'a Arc<dyn FileAccess>,
    pub write_locks: &'a PathWriteLocks,
    pub provider: &'a Arc<dyn Provider>,
    pub model: &'a Arc<RwLock<String>>,
    pub apply_provider: Option<Arc<dyn Provider>>,
    pub apply_model: Option<String>,
    pub thinking: f64,
    pub long_commands: LongCommands,
    pub debug_log: &'a Arc<SessionDebugLog>,
}

pub(in crate::session::turn_loop) fn register_workspace_tools(
    tools: &mut ToolRegistry,
    request: WorkspaceToolsRequest<'_>,
) {
    let WorkspaceToolsRequest {
        child,
        workspace_root,
        session_id,
        configuration,
        tasks,
        file_access,
        write_locks,
        provider,
        model,
        apply_provider,
        apply_model,
        thinking,
        long_commands,
        debug_log,
    } = request;
    let allowed = |name: &str| match child {
        Some(child) => child.allowed_tools.contains(&name),
        None => true,
    };
    let read_coverage = ReadCoverage::new();
    let snapshots = EditSnapshots::new();
    if allowed("bash") {
        tools.register(Arc::new(BashTool::new(
            workspace_root,
            Arc::clone(tasks),
            long_commands,
        )));
    }
    if allowed("read") {
        tools.register(Arc::new(ReadTool::new(
            workspace_root,
            session_id,
            configuration.clone(),
            read_coverage.clone(),
            snapshots.clone(),
            Arc::clone(file_access),
        )));
    }
    if allowed("edit") {
        let apply_model =
            apply_model.map_or_else(|| Arc::clone(model), |fixed| Arc::new(RwLock::new(fixed)));
        tools.register(Arc::new(
            EditTool::new(crate::tools::edit::EditToolSpec {
                workspace_root,
                session_id,
                configuration: configuration.clone(),
                read_coverage: read_coverage.clone(),
                write_locks: write_locks.clone(),
                snapshots: snapshots.clone(),
                apply_provider: apply_provider.unwrap_or_else(|| Arc::clone(provider)),
                apply_model,
                file_access: Arc::clone(file_access),
            })
            .with_thinking(thinking)
            .with_debug_log(Arc::clone(debug_log)),
        ));
    }
    if allowed("write") {
        tools.register(Arc::new(WriteTool::new(
            workspace_root,
            session_id,
            read_coverage,
            write_locks.clone(),
            snapshots,
            Arc::clone(file_access),
        )));
    }
}

pub(in crate::session::turn_loop) struct ExtensionToolsRequest<'a> {
    pub extensions: &'a LoadedExtensions,
    pub workspace_root: &'a Path,
    pub session_id: &'a str,
    pub write_locks: &'a PathWriteLocks,
    pub configuration: &'a SharedConfiguration,
    pub extension_credentials: Option<&'a CredentialStore>,
    pub mcp_manager: Option<&'a Arc<crate::mcp::McpClientManager>>,
    pub events: &'a Arc<dyn EventSink>,
}

pub(in crate::session::turn_loop) fn register_extension_tools(
    tools: &mut ToolRegistry,
    request: &ExtensionToolsRequest<'_>,
) {
    let ExtensionToolsRequest {
        extensions,
        workspace_root,
        session_id,
        write_locks,
        configuration,
        extension_credentials,
        mcp_manager,
        events,
    } = *request;
    for extension in &extensions.extensions {
        if !extension.enabled || extension.name == "mcp" {
            continue;
        }
        if let Some(scripted) = &extension.scripted {
            for tool in &scripted.tools {
                tools.register(Arc::new(
                    ExtensionTool::new(ExtensionToolSpec {
                        extension_name: extension.name.clone(),
                        runtime: Arc::clone(&scripted.runtime),
                        registration: tool.clone(),
                        declared: scripted.declared.clone(),
                        config_keys: extension.config_keys.clone(),
                        secrets: extension.secrets.clone(),
                        workspace_root: workspace_root.to_path_buf(),
                        session_id: session_id.to_owned(),
                        write_locks: write_locks.clone(),
                        configuration: Some(configuration.clone()),
                        credentials: extension_credentials.cloned(),
                    })
                    .with_mcp_manager(mcp_manager.cloned())
                    .with_events(Arc::clone(events)),
                ));
            }
        }
    }
    for error in extensions.errors.iter() {
        events.emit(SessionEvent::SystemNotice {
            message: error.to_string(),
        });
    }
}

pub(in crate::session::turn_loop) struct DelegationToolsRequest<'a> {
    pub children: &'a Arc<ChildRegistry>,
    pub factory: &'a ProviderFactory,
    pub configuration: &'a SharedConfiguration,
    pub database: &'a SessionDatabase,
    pub events: &'a Arc<dyn EventSink>,
    pub active_dynamic_workflows: &'a Arc<ActiveDynamicWorkflows>,
    pub workspace_root: &'a Path,
    pub saved_scripts: SavedScripts,
}

pub(in crate::session::turn_loop) fn register_delegation_tools(
    tools: &mut ToolRegistry,
    request: DelegationToolsRequest<'_>,
) {
    let DelegationToolsRequest {
        children,
        factory,
        configuration,
        database,
        events,
        active_dynamic_workflows,
        workspace_root,
        saved_scripts,
    } = request;
    let spawner = Arc::clone(children) as Arc<dyn crate::agents::ChildSpawner>;
    tools.register(Arc::new(crate::agents::SubagentTool::new(
        Arc::clone(&spawner),
        configuration.clone(),
        factory.providers().clone(),
        workspace_root.to_path_buf(),
        database.id().as_str(),
    )));
    tools.register(Arc::new(DynamicWorkflowTool {
        spawner,
        configuration: configuration.clone(),
        providers: factory.providers().clone(),
        database: database.clone(),
        events: Arc::clone(events),
        active: Arc::clone(active_dynamic_workflows),
        workspace_root: workspace_root.to_path_buf(),
        saved_scripts,
    }));
}

pub(in crate::session::turn_loop) struct ToolWiringContext<'a> {
    pub child: Option<&'a ChildContext>,
    pub workspace_root: &'a Path,
    pub current_dir: Option<&'a PathBuf>,
    pub extension_home: Option<&'a PathBuf>,
    pub session_id: &'a str,
    pub database: &'a SessionDatabase,
    pub plan_writer: &'a Arc<dyn PlanWriter>,
    pub asker: &'a Arc<dyn QuestionAsker>,
    pub configuration: &'a SharedConfiguration,
    pub tasks: &'a Arc<TaskRegistry>,
    pub file_access: &'a Arc<dyn FileAccess>,
    pub write_locks: &'a PathWriteLocks,
    pub provider: &'a Arc<dyn Provider>,
    pub model_lock: &'a Arc<RwLock<String>>,
    pub apply_provider: Option<Arc<dyn Provider>>,
    pub apply_model: Option<String>,
    pub thinking: f64,
    pub long_commands: LongCommands,
    pub debug_log: &'a Arc<SessionDebugLog>,
    pub extensions: &'a LoadedExtensions,
    pub extension_credentials: Option<&'a CredentialStore>,
    pub mcp_manager: Option<&'a Arc<crate::mcp::McpClientManager>>,
    pub events: &'a Arc<dyn EventSink>,
    pub children: Option<&'a Arc<ChildRegistry>>,
    pub active_dynamic_workflows: &'a Arc<ActiveDynamicWorkflows>,
    pub provider_factory: Option<&'a ProviderFactory>,
    pub saved_scripts: SavedScripts,
}

pub(in crate::session::turn_loop) fn wire_tools(
    tools: &mut ToolRegistry,
    ctx: ToolWiringContext<'_>,
) {
    if ctx.child.is_none() {
        register_primary_tools(
            tools,
            &PrimaryToolsRequest {
                workspace_root: ctx.workspace_root,
                current_dir: ctx.current_dir,
                extension_home: ctx.extension_home,
                database: ctx.database,
                plan_writer: ctx.plan_writer,
                asker: ctx.asker,
                configuration: ctx.configuration,
                events: ctx.events,
            },
        );
    }
    register_workspace_tools(
        tools,
        WorkspaceToolsRequest {
            child: ctx.child,
            workspace_root: ctx.workspace_root,
            session_id: ctx.session_id,
            configuration: ctx.configuration,
            tasks: ctx.tasks,
            file_access: ctx.file_access,
            write_locks: ctx.write_locks,
            provider: ctx.provider,
            model: ctx.model_lock,
            apply_provider: ctx.apply_provider,
            apply_model: ctx.apply_model,
            thinking: ctx.thinking,
            long_commands: ctx.long_commands,
            debug_log: ctx.debug_log,
        },
    );
    if ctx.child.is_none() {
        register_extension_tools(
            tools,
            &ExtensionToolsRequest {
                extensions: ctx.extensions,
                workspace_root: ctx.workspace_root,
                session_id: ctx.session_id,
                write_locks: ctx.write_locks,
                configuration: ctx.configuration,
                extension_credentials: ctx.extension_credentials,
                mcp_manager: ctx.mcp_manager,
                events: ctx.events,
            },
        );
    }
    if let (Some(children), Some(factory)) = (ctx.children, ctx.provider_factory) {
        register_delegation_tools(
            tools,
            DelegationToolsRequest {
                children,
                factory,
                configuration: ctx.configuration,
                database: ctx.database,
                events: ctx.events,
                active_dynamic_workflows: ctx.active_dynamic_workflows,
                workspace_root: ctx.workspace_root,
                saved_scripts: ctx.saved_scripts,
            },
        );
    }
}
