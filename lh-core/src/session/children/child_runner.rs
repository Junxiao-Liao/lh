//! Drives one child session: opens its database under its own ownership,
//! assembles the child engine with the resolved auxiliary provider, submits
//! the task and runs turns until the child's own background work drains.
//! The child shares the parent's extension states and guest; its hooks and
//! sandbox boundaries stay with the parent.

use std::{
    num::NonZeroU16,
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

use crate::{
    agents::{ChildSpawnRequest, prompt_for, tool_policy},
    configuration::SharedConfiguration,
    entry_tree::{EntryKind, entry_text},
    extensions::LoadedExtension,
    provider::{CatalogStore, ProviderFactory, Usage},
    session::{
        RequestUsages, Session, TITLE_LIMIT,
        turn_loop::{ChildContext, SessionCapabilities, SessionEngine, SessionRunner, TurnLoopError},
    },
    session_events::TaskState,
    store::{SessionDatabase, SessionId, TimestampMs},
    tools::{
        Answerer, ProjectGrantStore, QuestionAsker, Reviewer, ToolRegistry,
        UnavailableAsker, tasks::current_timestamp,
    },
};

/// The composition root's child-database opener: the full session schema
/// lives with the composition root, so the registry receives this narrow
/// capability instead of reaching it.
pub type ChildDatabaseOpener = Arc<
    dyn Fn(
            SessionId,
            TimestampMs,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<Output = Result<SessionDatabase, crate::session::SessionError>>
                    + Send,
            >,
        > + Send
        + Sync,
>;

/// The shared facts every child assembly needs, cloned from the parent's
/// composition. The child never constructs stores or installs deciders itself.
#[derive(Clone)]
pub struct ChildAssembly {
    pub workspace_root: PathBuf,
    pub parent_id: SessionId,
    pub parent_database: SessionDatabase,
    pub configuration: SharedConfiguration,
    pub provider_factory: ProviderFactory,
    pub catalog: CatalogStore,
    pub reviewer: Arc<dyn Reviewer>,
    pub answerer: Arc<dyn Answerer>,
    pub project_grants: ProjectGrantStore,
    pub extensions: Vec<LoadedExtension>,
    pub events: Arc<dyn crate::session_events::EventSink>,
    pub thinking: f64,
    pub opener: ChildDatabaseOpener,
    /// The parent gate: an external child's harness permission requests
    /// route through its approval view.
    pub parent_gate: Arc<crate::tools::ApprovalGate>,
    #[cfg(feature = "sandbox")]
    pub sandbox: Arc<crate::sandbox::SessionSandbox>,
}

/// What one child run produced: the end state, the full final report text,
/// the child's own spend and its database for spooling an oversized report.
pub struct ChildRunOutput {
    pub state: TaskState,
    pub report: String,
    pub usage: Option<Usage>,
    pub database: Option<SessionDatabase>,
}

pub async fn run(
    assembly: &ChildAssembly,
    request: &ChildSpawnRequest,
    child_id: &SessionId,
    interrupt: Arc<AtomicBool>,
    now: TimestampMs,
) -> ChildRunOutput {
    let Some(model) = &request.model else {
        return failed("a built-in child requires a resolved model".to_owned(), None);
    };
    let resolved = match assembly.provider_factory.resolve(model) {
        Ok(resolved) => resolved,
        Err(error) => return failed(error.to_string(), None),
    };
    let sessions_directory = crate::project_state::sessions_directory(&assembly.workspace_root);
    let database = match (assembly.opener)(child_id.clone(), now).await {
        Ok(database) => database,
        Err(error) => return failed(error.to_string(), None),
    };
    let ownership = match crate::session::SessionOwnership::acquire(
        sessions_directory.join(format!("{}.db", child_id.as_str())),
    ) {
        Ok(ownership) => ownership,
        Err(lock_file) => {
            return failed(
                format!("child session is open elsewhere: {}", lock_file.display()),
                Some(database),
            );
        }
    };
    let session = Session::new(&database);
    if let Err(error) = session.set_parent(&assembly.parent_id, now).await {
        return failed(error.to_string(), Some(database));
    }
    let title: String = format!("{}: {}", request.agent, request.label)
        .chars()
        .take(TITLE_LIMIT)
        .collect();
    if let Err(error) = session.set_title(&title, now).await {
        return failed(error.to_string(), Some(database));
    }
    if let Err(error) = session.set_model(&resolved.model, now).await {
        return failed(error.to_string(), Some(database));
    }
    let Some(agent) = crate::agents::builtin(&request.agent) else {
        return failed(format!("unknown agent {}", request.agent), Some(database));
    };
    let capabilities = SessionCapabilities {
        provider: resolved.provider,
        reviewer: Arc::clone(&assembly.reviewer),
        answerer: Arc::clone(&assembly.answerer),
        asker: Arc::new(UnavailableAsker) as Arc<dyn QuestionAsker>,
        tools: ToolRegistry::new(),
        extensions: None,
        events: Arc::clone(&assembly.events),
        model: resolved.model,
        thinking: assembly.thinking,
        configuration: assembly.configuration.clone(),
        catalog: assembly.catalog.clone(),
        apply_provider: None,
        apply_model: None,
        provider_factory: None,
    };
    let child = ChildContext {
        agent_prompt: prompt_for(agent.name).unwrap_or_default(),
        policy: tool_policy(agent.access),
        allowed_tools: agent.tools,
        parent_usage: RequestUsages::new(&assembly.parent_database),
        #[cfg(feature = "sandbox")]
        sandbox: Arc::clone(&assembly.sandbox),
    };
    let engine = SessionEngine::assemble_child(
        assembly.workspace_root.clone(),
        database.clone(),
        ownership,
        capabilities,
        assembly.project_grants.clone(),
        crate::extensions::LoadedExtensions {
            extensions: assembly.extensions.clone(),
            errors: Vec::new(),
        },
        Arc::clone(&interrupt),
        child,
    );
    let runner = SessionRunner::new(engine);
    let _ = runner.reconcile_background_tasks(now).await;
    if interrupt.load(std::sync::atomic::Ordering::Relaxed) {
        return ChildRunOutput {
            state: TaskState::Interrupted,
            report: String::new(),
            usage: None,
            database: Some(database),
        };
    }
    if let Err(error) = runner.submit(&request.task, now).await {
        return failed(error.to_string(), Some(database));
    }
    let drive = drive_turns(&runner, &interrupt).await;
    let report = last_assistant_text(&runner).await.unwrap_or_default();
    let usage = child_usage(&runner).await;
    let (state, report) = match drive {
        Ok(()) => (TaskState::Completed, report),
        Err(TurnLoopError::Interrupted) => (TaskState::Interrupted, report),
        Err(error) => (
            TaskState::Failed,
            if report.is_empty() {
                error.to_string()
            } else {
                format!("{report}\n[child failed: {error}]")
            },
        ),
    };
    ChildRunOutput {
        state,
        report,
        usage,
        database: Some(database),
    }
}

/// Runs turns until the child has no pending input and no live background
/// task of its own: a child's background completions drive its next turn
/// in-process, exactly as the parent's do.
async fn drive_turns(
    runner: &SessionRunner,
    interrupt: &AtomicBool,
) -> Result<(), TurnLoopError> {
    let mut now = current_timestamp;
    loop {
        runner.run_turns(&mut now).await?;
        if interrupt.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(TurnLoopError::Interrupted);
        }
        let tasks = runner.background_tasks().await?;
        if tasks.is_empty() && !runner.has_pending_input().await {
            return Ok(());
        }
        while !runner.has_pending_input().await && !interrupt.load(std::sync::atomic::Ordering::Relaxed)
        {
            if runner.background_tasks().await?.is_empty() {
                return Ok(());
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        if interrupt.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(TurnLoopError::Interrupted);
        }
        if !runner.has_pending_input().await {
            return Ok(());
        }
    }
}

async fn last_assistant_text(runner: &SessionRunner) -> Option<String> {
    let entries = runner
        .history_page(None, NonZeroU16::MAX)
        .await
        .ok()?;
    let entry = entries
        .iter()
        .rev()
        .find(|entry| entry.kind == EntryKind::AssistantMessage)?;
    entry_text(entry).ok()
}

async fn child_usage(runner: &SessionRunner) -> Option<Usage> {
    let totals = runner.usage_totals().await.ok()?;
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

fn failed(reason: String, database: Option<SessionDatabase>) -> ChildRunOutput {
    ChildRunOutput {
        state: TaskState::Failed,
        report: reason,
        usage: None,
        database,
    }
}