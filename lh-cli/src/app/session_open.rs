use std::path::PathBuf;

use super::{
    background,
    effect::Effect,
    executor::execute_one,
    state::{
        AppState, EngineMessage, GenerationStats, Overlay, PendingSessionAction, SessionOpened,
        SessionState, ToastKind,
    },
};
use crate::{
    sessions,
    startup::Handles,
    transcript::{Block, Transcript},
};

pub(super) fn populate_transcript(
    transcript: &mut Transcript,
    blocks: Vec<Block>,
    rewound_to_start: bool,
    plan: Vec<lh_core::PlanEntry>,
) {
    *transcript = Transcript::new(crate::transcript::DEFAULT_BLOCK_LIMIT);
    if blocks.is_empty() && rewound_to_start {
        transcript.push_local_system(rust_i18n::t!("app.rewound_to_start").to_string());
    } else {
        for block in blocks {
            transcript.push(block);
        }
    }
    if !plan.is_empty() {
        transcript.push(Block::Plan { entries: plan });
    }
}

pub async fn apply_startup_resume(
    target: crate::cli::ResumeTarget,
    state: &mut AppState,
    handles: &mut Handles,
) {
    match target {
        crate::cli::ResumeTarget::Picker => {
            let listings = sessions::load(handles.workspace_root()).await;
            state.push_overlay(Overlay::SessionPicker(sessions::SessionPicker::new(
                listings,
            )));
        }
        crate::cli::ResumeTarget::Last => {
            let listings = sessions::load(handles.workspace_root()).await;
            match listings.first() {
                Some(listing) => {
                    let mut noop = |_| {};
                    execute_one(
                        Effect::OpenSession {
                            id: listing.id.as_str().to_owned(),
                        },
                        state,
                        handles,
                        &mut noop,
                    )
                    .await;
                }
                None => {
                    state.set_toast(rust_i18n::t!("app.no_sessions_to_resume"), ToastKind::Info);
                }
            }
        }
        crate::cli::ResumeTarget::Session(id) => {
            let mut noop = |_| {};
            execute_one(Effect::OpenSession { id }, state, handles, &mut noop).await;
        }
    }
}

pub fn spawn_session_open(
    id: &str,
    after: PendingSessionAction,
    handles: &Handles,
) -> Result<(), String> {
    let pending = handles.prepare_open_session(id)?;
    let open_id = id.to_owned();
    tokio::spawn(async move {
        let result = crate::engine::SessionBridge::open(
            &pending.workspace_root,
            pending.project,
            &pending.session_id,
            pending.capabilities,
            pending.engine_tx.clone(),
        )
        .await;
        let _ = pending
            .engine_tx
            .send(EngineMessage::SessionOpened(Box::new(SessionOpened {
                id: open_id,
                result,
                after,
            })));
    });
    Ok(())
}

pub async fn finish_session_open(
    id: String,
    result: Result<crate::engine::SessionBridge, String>,
    after: PendingSessionAction,
    state: &mut AppState,
    handles: &mut Handles,
    on_mouse_capture: &mut impl FnMut(bool),
) {
    match result {
        Ok(bridge) => {
            handles.bridges.insert(id.clone(), bridge);
            let follow_up = match after {
                PendingSessionAction::Submit { text } => Effect::Submit { session: id, text },
                PendingSessionAction::OpenHistory => Effect::OpenSession { id },
                PendingSessionAction::LoadMemoryPresence => {
                    Effect::LoadMemoryPresence { session: id }
                }
                PendingSessionAction::SideRequest { question, cancel } => Effect::SideRequest {
                    session: id,
                    question,
                    cancel,
                },
                PendingSessionAction::RunSubtask {
                    backend,
                    agent,
                    task,
                } => Effect::RunSubtask {
                    session: id,
                    backend,
                    agent,
                    task,
                },
                PendingSessionAction::RunWorkflow {
                    name,
                    path,
                    origin,
                    arguments,
                } => Effect::RunWorkflow {
                    session: id,
                    name,
                    path,
                    origin,
                    arguments,
                },
                PendingSessionAction::RunResearch { launch } => Effect::RunResearch {
                    session: id,
                    launch,
                },
                PendingSessionAction::Reloaded => return,
            };
            Box::pin(execute_one(follow_up, state, handles, on_mouse_capture)).await;
        }
        Err(error) => match after {
            PendingSessionAction::OpenHistory => {
                spawn_open_read_only(handles, id, Some(error));
            }
            PendingSessionAction::LoadMemoryPresence => {
                state.set_toast(error, ToastKind::Error);
                state.study = crate::modes::StudyPhase::Idle;
            }
            PendingSessionAction::SideRequest { .. } => {
                let _ = handles.engine_tx.send(EngineMessage::BtwFinished {
                    session: id,
                    result: Err(error),
                });
            }
            PendingSessionAction::Submit { text } => {
                let _ = handles.engine_tx.send(EngineMessage::SubmitFailed {
                    session: id,
                    text,
                    error,
                });
            }
            PendingSessionAction::RunSubtask { .. }
            | PendingSessionAction::RunWorkflow { .. }
            | PendingSessionAction::RunResearch { .. }
            | PendingSessionAction::Reloaded => {
                state.set_toast(error, ToastKind::Error);
            }
        },
    }
}

pub async fn open_loaded_session(id: String, state: &mut AppState, handles: &Handles) {
    let branch = match handles.bridges.get(&id) {
        Some(bridge) => background::load_active_branch(bridge.runner()).await,
        None => background::LoadedBranch {
            blocks: Vec::new(),
            rewound_to_start: false,
        },
    };
    let title = branch
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::User { text } => {
                let display = crate::skills::display_text(text);
                let first = display.lines().next().unwrap_or("").trim();
                if first.chars().count() <= 32 {
                    Some(first.to_owned())
                } else {
                    let prefix: String = first.chars().take(31).collect();
                    Some(format!("{prefix}…"))
                }
            }
            _ => None,
        })
        .unwrap_or_default();
    let model = handles
        .default_model
        .clone()
        .unwrap_or_else(|| "no model".to_owned());
    let session_state = state
        .sessions
        .entry(id.clone())
        .or_insert_with(|| SessionState::new(&id, &model));
    let mut plan = Vec::new();
    if let Some(bridge) = handles.bridges.get(&id) {
        let (loaded_plan, totals, tasks, children) = tokio::join!(
            bridge.runner().plan(),
            bridge.runner().usage_totals(),
            bridge.runner().background_tasks(),
            bridge.runner().children(),
        );
        plan = loaded_plan.unwrap_or_default();
        if let Ok(totals) = totals {
            session_state.generation = GenerationStats::from_totals(totals);
        }
        session_state.tasks = tasks.unwrap_or_default();
        session_state.children = children;
    }
    populate_transcript(
        &mut session_state.transcript,
        branch.blocks,
        branch.rewound_to_start,
        plan,
    );
    state.tabs.open(&id, &title);
    state.clear_overlays();
}

pub fn spawn_open_read_only(handles: &Handles, id: String, fallback_error: Option<String>) {
    let workspace_root = handles.workspace_root().to_path_buf();
    let default_model = handles.default_model.clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        match open_read_only_inner(&workspace_root, default_model.as_deref(), &id).await {
            Ok((branch, model)) => {
                let _ = tx.send(EngineMessage::ReadOnlyLoaded {
                    session: id,
                    blocks: branch.blocks,
                    rewound_to_start: branch.rewound_to_start,
                    model,
                });
            }
            Err(error) => {
                let _ = tx.send(EngineMessage::ConfigWritten(Err(
                    fallback_error.unwrap_or(error),
                )));
            }
        }
    });
}

pub fn spawn_export_transcript(state: &AppState, handles: &Handles, session: String) {
    let runner = handles
        .bridges
        .get(&session)
        .map(|bridge| std::sync::Arc::clone(bridge.runner()));
    let model_hint = state
        .sessions
        .get(&session)
        .map(|session_state| session_state.model.clone())
        .or_else(|| handles.default_model.clone());
    let workspace_root = handles.workspace_root().to_path_buf();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = export_transcript_inner(workspace_root, session, runner, model_hint).await;
        let _ = tx.send(EngineMessage::ExportFinished(result));
    });
}

async fn export_transcript_inner(
    workspace_root: PathBuf,
    session: String,
    runner: Option<std::sync::Arc<lh_core::SessionRunner>>,
    model_hint: Option<String>,
) -> Result<PathBuf, String> {
    let (blocks, model) = match runner {
        Some(runner) => {
            let blocks = background::load_history_blocks(&runner).await;
            let model = model_hint.unwrap_or_else(|| "no model".to_owned());
            (blocks, model)
        }
        None => {
            let (branch, model) =
                open_read_only_inner(&workspace_root, model_hint.as_deref(), &session).await?;
            (branch.blocks, model)
        }
    };
    let markdown = crate::transcript::transcript_markdown(&session, &model, &blocks);
    let name: String = session
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect();
    let path = workspace_root.join(format!("lh-transcript-{name}.md"));
    let write_path = path.clone();
    tokio::task::spawn_blocking(move || std::fs::write(&write_path, markdown))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;
    Ok(path)
}

pub async fn open_read_only_inner(
    workspace_root: &std::path::Path,
    default_model: Option<&str>,
    id: &str,
) -> Result<(background::LoadedBranch, String), String> {
    let session_id = lh_core::SessionId::new(id).map_err(|error| error.to_string())?;
    let sessions_dir = workspace_root.join(".agents").join("sessions");
    let view = lh_core::bootstrap::open_read_only_session(&sessions_dir, &session_id)
        .await
        .map_err(|error| error.to_string())?;
    let metadata = view.metadata().await.map_err(|error| error.to_string())?;
    let entries = view
        .active_branch_entries()
        .await
        .map_err(|error| error.to_string())?;
    let rewound_to_start = entries.is_empty()
        && view
            .history_page(None, std::num::NonZeroU16::MIN)
            .await
            .is_ok_and(|page| !page.is_empty());
    let model = metadata
        .model
        .unwrap_or_else(|| default_model.unwrap_or("no model").to_owned());
    Ok((
        background::LoadedBranch {
            blocks: background::entries_to_blocks(&entries),
            rewound_to_start,
        },
        model,
    ))
}
