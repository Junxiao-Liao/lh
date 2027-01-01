use lh_core::api::session::{ContextUsage, MessageEntry};

use crate::{
    app::{event::MeasuredContext, state::EngineMessage},
    engine::now_ms,
    sessions,
    startup::Handles,
    transcript::{Block, entries_to_blocks},
};

const PAGE_SIZE: std::num::NonZeroU16 = match std::num::NonZeroU16::new(200) {
    Some(value) => value,
    None => std::num::NonZeroU16::MIN,
};

#[derive(Default)]
pub struct LoadedBranch {
    pub title: String,
    pub blocks: Vec<Block>,
    pub rewound_to_start: bool,
    pub problem: Option<String>,
}

pub fn spawn_load_sessions(handles: &Handles) {
    let workspace_root = handles.workspace_root().to_path_buf();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let listings = sessions::load(&workspace_root).await;
        let _ = tx.send(EngineMessage::SessionsLoaded(listings));
    });
}

pub fn spawn_refresh_skills(handles: &Handles) {
    let workspace_root = handles.workspace_root().to_path_buf();
    let current_dir = handles.current_dir.clone();
    let home = handles.home().to_path_buf();
    let tx = handles.engine_tx.clone();
    tokio::task::spawn_blocking(move || {
        let catalog =
            lh_core::bootstrap::discover_skills(&workspace_root, Some(&current_dir), Some(&home));
        let _ = tx.send(EngineMessage::SkillsLoaded(catalog));
    });
}

pub fn spawn_load_skill(
    handles: &Handles,
    session: String,
    name: String,
    args: String,
    typed: Option<String>,
) {
    let workspace_root = handles.workspace_root().to_path_buf();
    let current_dir = handles.current_dir.clone();
    let home = handles.home().to_path_buf();
    let tx = handles.engine_tx.clone();
    tokio::task::spawn_blocking(move || {
        let skill =
            lh_core::bootstrap::load_skill(&workspace_root, Some(&current_dir), Some(&home), &name);
        let _ = tx.send(EngineMessage::SkillLoaded {
            session,
            name,
            args,
            typed,
            skill,
        });
    });
}

pub fn spawn_load_files(handles: &mut Handles, request_id: u64, session: String, prefix: String) {
    if let Some(token) = handles.file_completion_job.take() {
        token.cancel();
    }
    let cancellation = tokio_util::sync::CancellationToken::new();
    handles.file_completion_job = Some(cancellation.clone());
    let workspace_root = handles.workspace_root().to_path_buf();
    let tx = handles.engine_tx.clone();
    tokio::task::spawn_blocking(move || {
        let files = crate::composer::complete_files(&workspace_root, &prefix, 100, &cancellation);
        if !cancellation.is_cancelled() {
            let _ = tx.send(EngineMessage::FilesLoaded {
                request_id,
                session,
                prefix,
                files,
            });
        }
    });
}

pub fn spawn_load_tree(handles: &Handles, session: &str) {
    let runner = handles
        .bridges
        .get(session)
        .map(|bridge| std::sync::Arc::clone(bridge.runner()));
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let tree = match runner {
            Some(runner) => load_tree(&runner).await,
            None => LoadedTree::default(),
        };
        let _ = tx.send(EngineMessage::TreeLoaded(tree));
    });
}

pub fn spawn_load_plan(handles: &Handles, session: &str) {
    let runner = handles
        .bridges
        .get(session)
        .map(|bridge| std::sync::Arc::clone(bridge.runner()));
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let plan = match runner {
            Some(runner) => runner.plan().await.map_err(|error| error.to_string()),
            None => Err(rust_i18n::t!("app.no_active_session_yet_send").to_string()),
        };
        let _ = tx.send(EngineMessage::PlanLoaded(plan));
    });
}

pub fn spawn_measure_context(handles: &Handles, session: String, model: String) {
    let runner = handles
        .bridges
        .get(&session)
        .map(|bridge| std::sync::Arc::clone(bridge.runner()));
    let catalog_store = handles.catalog_store().clone();
    let providers = handles.providers().clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let (usage, masked_outputs) = match runner {
            Some(runner) => (
                runner.context_usage().await.ok(),
                runner.masked_outputs().await.ok(),
            ),
            None => {
                let entry = providers.find_model(&catalog_store, &model).await;
                let usage = ContextUsage {
                    tokens: None,
                    window: entry.and_then(|entry| entry.context_window),
                };
                (Some(usage), None)
            }
        };
        let effort_levels = providers.thinking_levels(&catalog_store, &model).await;
        let _ = tx.send(EngineMessage::ContextMeasured {
            session,
            model,
            measured: MeasuredContext {
                usage,
                effort_levels,
                masked_outputs,
            },
        });
    });
}

pub fn spawn_load_context(handles: &Handles, session: &str) {
    let runner = handles
        .bridges
        .get(session)
        .map(|bridge| std::sync::Arc::clone(bridge.runner()));
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let (report, totals) = match runner {
            Some(runner) => {
                let (report_res, totals_res) =
                    tokio::join!(runner.context_report(), runner.usage_totals());
                let report = report_res.map(Box::new).map_err(|error| error.to_string());
                let totals = totals_res.ok().map(Box::new);
                (report, totals)
            }
            None => (
                Err(rust_i18n::t!("app.no_active_session_yet_send").to_string()),
                None,
            ),
        };
        let _ = tx.send(EngineMessage::ContextLoaded { report, totals });
    });
}

pub fn spawn_request_compaction(handles: &Handles, session: String, instructions: Option<String>) {
    let runner = handles
        .bridges
        .get(&session)
        .map(|bridge| std::sync::Arc::clone(bridge.runner()));
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = match runner {
            Some(runner) => {
                let mut clock = now_ms;
                runner
                    .request_compaction(instructions, &mut clock)
                    .await
                    .map_err(|error| error.to_string())
            }
            None => Err(rust_i18n::t!("app.no_active_session_yet_send").to_string()),
        };
        let _ = tx.send(EngineMessage::CompactionRequested { session, result });
    });
}

pub fn spawn_load_task_output(
    handles: &Handles,
    session: String,
    task_id: lh_core::api::session::TaskId,
) {
    let runner = session_runner(handles, &session);
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let output = match runner {
            Some(runner) => task_output(&runner, &task_id).await,
            None => Err(rust_i18n::t!("app.no_active_session").to_string()),
        };
        let _ = tx.send(EngineMessage::TaskOutputLoaded { session, output });
    });
}

pub fn spawn_refresh_task_output(
    handles: &Handles,
    session: &str,
    task_id: lh_core::api::session::TaskId,
) {
    let Some(runner) = session_runner(handles, session) else {
        return;
    };
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        if let Ok(task) = task_output(&runner, &task_id).await {
            let _ = tx.send(EngineMessage::TaskOutputRefreshed(task));
        }
    });
}

fn session_runner(
    handles: &Handles,
    session: &str,
) -> Option<std::sync::Arc<lh_core::api::session::SessionRunner>> {
    let bridge = handles.bridges.get(session)?;
    Some(std::sync::Arc::clone(bridge.runner()))
}

async fn task_output(
    runner: &lh_core::api::session::SessionRunner,
    task_id: &lh_core::api::session::TaskId,
) -> Result<crate::tasks::TaskOutput, String> {
    let query = runner
        .task_output(task_id, 0)
        .await
        .map_err(|error| error.to_string())?;
    Ok(crate::tasks::TaskOutput {
        summary: query.record.summary(),
        command: query.record.command,
        started_at: query.record.started_at,
        ended_at: query.record.ended_at,
        output: query.output,
    })
}

pub async fn load_active_branch(runner: &lh_core::api::session::SessionRunner) -> LoadedBranch {
    let (entries, problem) = match runner.active_branch_entries().await {
        Ok(entries) => (entries, None),
        Err(error) => (Vec::new(), Some(error.to_string())),
    };
    let rewound_to_start = entries.is_empty()
        && runner
            .history_page(None, std::num::NonZeroU16::MIN)
            .await
            .is_ok_and(|page| !page.is_empty());
    let stored_title = runner
        .metadata()
        .await
        .ok()
        .and_then(|metadata| metadata.title);
    let blocks = entries_to_blocks(&entries, &runner.project_state());
    LoadedBranch {
        title: session_title(stored_title.as_deref(), &blocks),
        blocks,
        rewound_to_start,
        problem,
    }
}

pub fn session_title(stored: Option<&str>, blocks: &[Block]) -> String {
    stored
        .or_else(|| {
            blocks.iter().find_map(|block| match block {
                Block::User { text, .. } => Some(text.as_str()),
                _ => None,
            })
        })
        .map_or_default(sessions::title_line)
}

pub async fn load_history_blocks(
    runner: &lh_core::api::session::SessionRunner,
) -> Result<Vec<Block>, String> {
    let entries = runner
        .active_branch_entries()
        .await
        .map_err(|error| error.to_string())?;
    Ok(entries_to_blocks(&entries, &runner.project_state()))
}

#[derive(Default)]
pub struct LoadedTree {
    pub entries: Vec<MessageEntry>,
    pub active_leaf: Option<lh_core::api::session::EntryOrdinal>,
    pub problem: Option<String>,
}

async fn load_tree(runner: &lh_core::api::session::SessionRunner) -> LoadedTree {
    let mut tree = LoadedTree::default();
    let mut after = None;
    loop {
        match runner.history_page(after, PAGE_SIZE).await {
            Err(error) => {
                tree.problem = Some(error.to_string());
                break;
            }
            Ok(page) => {
                let Some(last) = page.last() else {
                    break;
                };
                after = Some(last.ordinal);
                tree.entries.extend(page);
            }
        }
    }
    tree.active_leaf = runner.active_leaf().await.ok().flatten();
    tree
}
