use rust_i18n::t;
use std::{
    collections::HashMap,
    num::NonZeroU16,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::{
    agents::{
        AgentDefinition, ChildSpawnRequest, ChildToolCallSnapshot, configured_effort_override,
        prompt_for, tool_policy,
    },
    configuration::{ConfigurationKey, SharedConfiguration},
    entry_tree::{EntryKind, EntryTree, entry_text, payload_partial_assistant},
    extensions::{LoadedExtension, LoadedExtensions, with_own_states},
    provider::{ProviderFactory, ThinkingValue, Usage, keys::ThinkingKey},
    session::{
        RequestUsages, Session,
        turn_loop::{
            ChildContext, InterruptSignal, NativeDelegation, SessionCapabilities, SessionEngine,
            SessionRunner, TurnLoopError,
        },
        usage_totals,
    },
    session_events::TaskState,
    store::{SessionDatabase, SessionId, TimestampMs},
    tools::{
        Answerer, LongCommands, OutputFiles, ProjectGrantStore, QuestionAsker, Reviewer,
        ToolRegistry, UnavailableAsker,
        results::{payload_tool_call, payload_tool_result},
        tasks::current_timestamp,
    },
};

use super::child_events::ChildEventSink;

pub(super) type ChildDatabaseOpener = Arc<
    dyn Fn(
            SessionId,
            TimestampMs,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<
                        Output = Result<SessionDatabase, crate::session::SessionError>,
                    > + Send,
            >,
        > + Send
        + Sync,
>;

pub(super) type ChildReadOnlyOpener = Arc<
    dyn Fn(
            SessionId,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<
                        Output = Result<Option<SessionDatabase>, crate::session::SessionError>,
                    > + Send,
            >,
        > + Send
        + Sync,
>;

#[derive(Clone)]
pub(crate) struct ChildDatabaseOpeners {
    pub open_writable: ChildDatabaseOpener,
    pub open_read_only: ChildReadOnlyOpener,
}

#[derive(Clone)]
pub(super) struct ChildExecutionSlots {
    pub runner: Arc<OnceLock<Arc<SessionRunner>>>,
    pub database: Arc<Mutex<Option<SessionDatabase>>>,
    pub ended: Arc<AtomicBool>,
}

impl ChildExecutionSlots {
    pub(super) fn new() -> Self {
        Self {
            runner: Arc::new(OnceLock::new()),
            database: Arc::new(Mutex::new(None)),
            ended: Arc::new(AtomicBool::new(false)),
        }
    }

    pub(super) fn cached_database(&self) -> Option<SessionDatabase> {
        self.database
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

#[derive(Clone)]
pub(crate) struct ChildAssembly {
    pub workspace_root: std::path::PathBuf,
    pub parent_id: SessionId,
    pub parent_database: SessionDatabase,
    pub configuration: SharedConfiguration,
    pub provider_factory: ProviderFactory,
    pub reviewer: Arc<dyn Reviewer>,
    pub answerer: Arc<dyn Answerer>,
    pub project_grants: ProjectGrantStore,
    pub extensions: Vec<LoadedExtension>,
    pub events: Arc<dyn crate::session_events::EventSink>,
    pub thinking: f64,
    pub openers: ChildDatabaseOpeners,
    #[cfg(feature = "sandbox")]
    pub sandbox: Arc<crate::sandbox::SessionSandbox>,
}

pub(super) struct ChildRunOutput {
    pub state: TaskState,
    pub report: String,
    pub failure_reason: Option<String>,
    pub resumable: bool,
    pub usage: Option<Usage>,
    pub database: Option<SessionDatabase>,
}

pub(super) struct ChildDatabaseInspection {
    pub last_output: Option<String>,
    pub recent_tool_calls: Vec<ChildToolCallSnapshot>,
    pub last_completed_step: Option<String>,
    pub output_spool_path: Option<String>,
}

#[cfg(feature = "sandbox")]
fn build_child_context(assembly: &ChildAssembly, agent: &AgentDefinition) -> ChildContext {
    ChildContext {
        agent_prompt: prompt_for(agent.name).unwrap_or_default(),
        policy: tool_policy(agent.access),
        allowed_tools: agent.tools,
        parent_usage: RequestUsages::new(&assembly.parent_database),
        sandbox: Arc::clone(&assembly.sandbox),
    }
}

#[cfg(not(feature = "sandbox"))]
fn build_child_context(assembly: &ChildAssembly, agent: &AgentDefinition) -> ChildContext {
    ChildContext {
        agent_prompt: prompt_for(agent.name).unwrap_or_default(),
        policy: tool_policy(agent.access),
        allowed_tools: agent.tools,
        parent_usage: RequestUsages::new(&assembly.parent_database),
    }
}

struct PreparedChildSession {
    ownership: Arc<crate::session::SessionOwnership>,
    database: SessionDatabase,
    agent: &'static AgentDefinition,
    provider: Arc<dyn crate::provider::Provider>,
    full_model: String,
    thinking: f64,
    events: Arc<dyn crate::session_events::EventSink>,
}

async fn prepare_child_session(
    assembly: &ChildAssembly,
    request: &ChildSpawnRequest,
    child_id: &SessionId,
    slots: &ChildExecutionSlots,
    now: TimestampMs,
) -> Result<PreparedChildSession, Box<ChildRunOutput>> {
    let model = &request.model;
    let resolved = assembly
        .provider_factory
        .resolve(model)
        .map_err(|error| Box::new(failed(error.to_string(), None, request.resuming)))?;
    let sessions_directory = crate::project_state::sessions_directory(&assembly.workspace_root);
    let ownership = crate::session::SessionOwnership::acquire(
        sessions_directory.join(format!("{}.db", child_id.as_str())),
    )
    .map_err(|error| {
        let reason = t!(
            crate::session::strings::CHILD_OPEN_ELSEWHERE,
            path = error.to_string()
        )
        .to_string();
        Box::new(failed(reason, None, request.resuming))
    })?;
    let database = (assembly.openers.open_writable)(child_id.clone(), now)
        .await
        .map_err(|error| Box::new(failed(error.to_string(), None, request.resuming)))?;
    *slots
        .database
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(database.clone());
    let session = Session::new(&database);
    if !request.resuming {
        if let Err(error) = session.set_parent(&assembly.parent_id, now).await {
            return Err(Box::new(failed(error.to_string(), Some(database), true)));
        }
        let title = format!("{}: {}", request.agent, request.label);
        if let Err(error) = session.set_title(&title, now).await {
            return Err(Box::new(failed(error.to_string(), Some(database), true)));
        }
    }
    let full_model = model.as_str().to_owned();
    if let Err(error) = session.set_model(&full_model, now).await {
        return Err(Box::new(failed(error.to_string(), Some(database), true)));
    }
    let Some(agent) = crate::agents::builtin(&request.agent) else {
        let reason = t!(
            crate::session::strings::UNKNOWN_AGENT,
            agent = request.agent.as_str()
        )
        .to_string();
        return Err(Box::new(failed(reason, Some(database), true)));
    };
    let config = assembly.configuration.get();
    let thinking = request
        .effort
        .or_else(|| configured_effort_override(&config, &request.agent).map(ThinkingValue::as_f64))
        .unwrap_or_else(|| {
            if config.source(ThinkingKey::NAME).is_some() {
                ThinkingKey::resolve(&config).as_f64()
            } else {
                assembly.thinking
            }
        });
    Ok(PreparedChildSession {
        ownership,
        database,
        agent,
        provider: resolved.provider,
        full_model,
        thinking,
        events: Arc::new(ChildEventSink {
            parent: Arc::clone(&assembly.events),
            parent_waits: !request.background,
            response_usages: request.response_usages.clone(),
        }),
    })
}

fn assemble_child_runner(
    assembly: &ChildAssembly,
    prepared: PreparedChildSession,
    interrupt: Arc<InterruptSignal>,
) -> (Arc<SessionRunner>, SessionDatabase) {
    let database = prepared.database;
    let capabilities = SessionCapabilities {
        provider: prepared.provider,
        reviewer: Arc::clone(&assembly.reviewer),
        answerer: Arc::clone(&assembly.answerer),
        asker: Arc::new(UnavailableAsker) as Arc<dyn QuestionAsker>,
        tools: ToolRegistry::new(),
        extensions: None,
        current_dir: None,
        events: prepared.events,
        model: prepared.full_model,
        thinking: prepared.thinking,
        configuration: assembly.configuration.clone(),
        apply_provider: None,
        apply_model: None,
        provider_factory: None,
        native_delegation: NativeDelegation::Enabled,
        long_commands: LongCommands::move_to_background(),
    };
    let engine = SessionEngine::assemble_child(
        crate::session::turn_loop::SessionAssembleRequest {
            workspace_root: assembly.workspace_root.clone(),
            database: database.clone(),
            ownership: prepared.ownership,
            capabilities,
            project_grants: assembly.project_grants.clone(),
            project_trust: None,
            extensions: Arc::new(LoadedExtensions {
                extensions: with_own_states(&assembly.extensions),
                errors: Arc::default(),
            }),
            owns_mcp_manager: false,
            extension_credentials: None,
            mcp_manager: None,
            interrupt_signal: interrupt,
            child_openers: None,
        },
        build_child_context(assembly, prepared.agent),
    );
    (Arc::new(SessionRunner::new(engine)), database)
}

async fn end_child_session(runner: &SessionRunner, slots: &ChildExecutionSlots) {
    if !slots.ended.swap(true, Ordering::AcqRel) {
        Box::pin(runner.end_session()).await;
    }
}

pub(super) async fn run(
    assembly: &ChildAssembly,
    request: &ChildSpawnRequest,
    child_id: &SessionId,
    interrupt: Arc<InterruptSignal>,
    slots: ChildExecutionSlots,
    now: TimestampMs,
) -> ChildRunOutput {
    let prepared = match prepare_child_session(assembly, request, child_id, &slots, now).await {
        Ok(prepared) => prepared,
        Err(output) => return *output,
    };
    let (runner, database) = assemble_child_runner(assembly, prepared, Arc::clone(&interrupt));
    let _ = slots.runner.set(Arc::clone(&runner));
    let _ = runner.reconcile_background_tasks(now).await;
    let _ = runner.reconcile_lost_results(now).await;
    if interrupt.is_requested() {
        end_child_session(&runner, &slots).await;
        return ChildRunOutput {
            state: TaskState::Interrupted,
            report: String::new(),
            failure_reason: Some(t!(crate::session::strings::CHILD_CANCELLED).to_string()),
            resumable: true,
            usage: None,
            database: Some(database),
        };
    }
    if let Err(error) = runner.submit(request.task.as_str(), now).await {
        end_child_session(&runner, &slots).await;
        return failed(error.to_string(), Some(database), true);
    }
    let drive = Box::pin(drive_turns(&runner, &interrupt)).await;
    end_child_session(&runner, &slots).await;
    let report = last_assistant_text(&runner).await.unwrap_or_default();
    let usage = recorded_usage(&database).await;
    finish_child_output(drive, report, usage, database)
}

fn finish_child_output(
    drive: Result<(), TurnLoopError>,
    report: String,
    usage: Option<Usage>,
    database: SessionDatabase,
) -> ChildRunOutput {
    let (state, report, failure_reason) = match drive {
        Ok(()) => (TaskState::Completed, report, None),
        Err(TurnLoopError::Interrupted) => (
            TaskState::Interrupted,
            report,
            Some(t!(crate::session::strings::CHILD_CANCELLED).to_string()),
        ),
        Err(error) => {
            let reason = error.to_string();
            let combined = if report.is_empty() {
                reason.clone()
            } else {
                t!(
                    crate::session::strings::CHILD_REPORT_FAILED,
                    report = report.as_str(),
                    error = reason.as_str()
                )
                .to_string()
            };
            (TaskState::Failed, combined, Some(reason))
        }
    };
    ChildRunOutput {
        state,
        report,
        failure_reason,
        resumable: true,
        usage,
        database: Some(database),
    }
}

pub(super) async fn inspect_database(database: &SessionDatabase) -> ChildDatabaseInspection {
    let tree = EntryTree::new(database);
    let entries = match tree.active_leaf().await.ok().flatten() {
        Some(leaf) => tree.branch_entries(leaf, None).await.unwrap_or_default(),
        None => Vec::new(),
    };
    let mut call_names: HashMap<String, String> = HashMap::new();
    let mut tool_calls: Vec<ChildToolCallSnapshot> = Vec::new();
    let mut last_output: Option<String> = None;
    let mut last_completed_step: Option<String> = None;
    for entry in &entries {
        match entry.kind {
            EntryKind::AssistantMessage => {
                if let Ok(text) = entry_text(entry) {
                    last_output = Some(text);
                    last_completed_step =
                        Some(format!("assistant message at entry #{}", entry.ordinal.0));
                }
            }
            EntryKind::PartialAssistant => {
                if let Ok(partial) = payload_partial_assistant(&entry.payload)
                    && !partial.text.trim().is_empty()
                {
                    last_output = Some(partial.text);
                }
            }
            EntryKind::ToolCall => {
                if let Ok(call) = payload_tool_call(&entry.payload) {
                    call_names.insert(call.call_id, call.tool_name);
                }
            }
            EntryKind::ToolResult => {
                if let Ok(result) = payload_tool_result(&entry.payload) {
                    let tool_name = call_names
                        .get(&result.call_id)
                        .cloned()
                        .unwrap_or_else(|| result.tool_name.clone());
                    let outcome = format!("{:?}", result.execution_outcome).to_ascii_lowercase();
                    last_completed_step = Some(format!("tool {tool_name} ({outcome})"));
                    tool_calls.push(ChildToolCallSnapshot {
                        call_id: result.call_id,
                        tool_name,
                        outcome,
                    });
                }
            }
            _ => {}
        }
    }
    let keep = tool_calls.len().saturating_sub(10);
    let recent_tool_calls = tool_calls.into_iter().skip(keep).collect();
    let output_spool_path = OutputFiles::new(database)
        .latest()
        .await
        .ok()
        .flatten()
        .map(|file| file.path);
    ChildDatabaseInspection {
        last_output,
        recent_tool_calls,
        last_completed_step,
        output_spool_path,
    }
}

async fn drive_turns(
    runner: &SessionRunner,
    interrupt: &InterruptSignal,
) -> Result<(), TurnLoopError> {
    let mut now = current_timestamp;
    loop {
        Box::pin(runner.run_turns(&mut now)).await?;
        if interrupt.is_requested() {
            return Err(TurnLoopError::Interrupted);
        }
        let tasks = runner.background_tasks().await?;
        if tasks.is_empty() && !runner.has_pending_input().await {
            return Ok(());
        }
        while !runner.has_pending_input().await && !interrupt.is_requested() {
            if runner.background_tasks().await?.is_empty() {
                return Ok(());
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        if interrupt.is_requested() {
            return Err(TurnLoopError::Interrupted);
        }
        if !runner.has_pending_input().await {
            return Ok(());
        }
    }
}

async fn last_assistant_text(runner: &SessionRunner) -> Option<String> {
    let entries = runner.history_page(None, NonZeroU16::MAX).await.ok()?;
    let entry = entries
        .iter()
        .rev()
        .find(|entry| entry.kind == EntryKind::AssistantMessage)?;
    entry_text(entry).ok()
}

pub(super) async fn recorded_usage(database: &SessionDatabase) -> Option<Usage> {
    let totals = usage_totals(&RequestUsages::new(database).all().await.ok()?);
    let kinds = [totals.turn, totals.side, totals.summary];
    let reported: u64 = kinds.iter().map(|kind| kind.reported).sum();
    if reported == 0 {
        return None;
    }
    Some(Usage {
        uncached_input: kinds.iter().map(|kind| kind.uncached_input).sum(),
        cache_read: kinds.iter().map(|kind| kind.cache_read).sum(),
        cache_write: kinds.iter().map(|kind| kind.cache_write).sum(),
        output: kinds.iter().map(|kind| kind.output).sum(),
        reasoning: kinds
            .iter()
            .filter_map(|kind| kind.reasoning)
            .reduce(|total, value| total + value),
    })
}

fn failed(reason: String, database: Option<SessionDatabase>, resumable: bool) -> ChildRunOutput {
    ChildRunOutput {
        state: TaskState::Failed,
        report: reason.clone(),
        failure_reason: Some(reason),
        resumable,
        usage: None,
        database,
    }
}
