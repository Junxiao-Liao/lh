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
    plan: Vec<lh_core::api::session::PlanEntry>,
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

pub(super) async fn apply_startup_resume(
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
                    Box::pin(execute_one(
                        Effect::OpenSession {
                            id: listing.id.as_str().to_owned(),
                        },
                        state,
                        handles,
                    ))
                    .await;
                }
                None => {
                    state.set_toast(rust_i18n::t!("app.no_sessions_to_resume"), ToastKind::Info);
                }
            }
        }
        crate::cli::ResumeTarget::Session(id) => {
            Box::pin(execute_one(Effect::OpenSession { id }, state, handles)).await;
        }
    }
}

pub(super) fn spawn_session_open(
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

pub(super) async fn finish_session_open(
    id: String,
    result: Result<crate::engine::SessionBridge, String>,
    after: PendingSessionAction,
    state: &mut AppState,
    handles: &mut Handles,
) {
    match result {
        Ok(bridge) => {
            handles.bridges.insert(id.clone(), bridge);
            handles.start_storage_cleanup();
            let follow_up = match after {
                PendingSessionAction::Submit { text } => Effect::Submit { session: id, text },
                PendingSessionAction::OpenHistory => Effect::OpenSession { id },
                PendingSessionAction::SideRequest { question, cancel } => Effect::SideRequest {
                    session: id,
                    question,
                    cancel,
                },
                PendingSessionAction::RunSubtask { agent, task } => Effect::RunSubtask {
                    session: id,
                    agent,
                    task,
                },
                PendingSessionAction::RunDynamicWorkflow {
                    name,
                    path,
                    origin,
                    arguments,
                } => Effect::RunDynamicWorkflow {
                    session: id,
                    name,
                    path,
                    origin,
                    arguments,
                },
                PendingSessionAction::RunDeepResearch { launch } => Effect::RunDeepResearch {
                    session: id,
                    launch,
                },
                PendingSessionAction::Reloaded => {
                    return submit_texts_sent_during_reopen(id, state, handles).await;
                }
            };
            Box::pin(execute_one(follow_up, state, handles)).await;
        }
        Err(error) => match after {
            PendingSessionAction::OpenHistory => {
                spawn_open_read_only(handles, id, Some(error), false, 0);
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
            | PendingSessionAction::RunDynamicWorkflow { .. }
            | PendingSessionAction::RunDeepResearch { .. } => {
                state.set_toast(error, ToastKind::Error);
            }
            PendingSessionAction::Reloaded => {
                state.set_toast(error, ToastKind::Error);
                submit_texts_sent_during_reopen(id, state, handles).await;
            }
        },
    }
}

async fn submit_texts_sent_during_reopen(
    session: String,
    state: &mut AppState,
    handles: &mut Handles,
) {
    let texts = handles
        .submits_during_reopen
        .remove(&session)
        .unwrap_or_default();
    for text in texts {
        let session = session.clone();
        Box::pin(execute_one(
            Effect::Submit { session, text },
            state,
            handles,
        ))
        .await;
    }
}

pub(super) async fn open_loaded_session(id: String, state: &mut AppState, handles: &Handles) {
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
        .unwrap_or_else(|| rust_i18n::t!("app.no_model").to_string());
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
    background::spawn_load_model_window(handles, &id, &session_state.model);
    session_state.read_only = false;
    if !title.is_empty() {
        session_state.title = title;
    }
    populate_transcript(
        &mut session_state.transcript,
        branch.blocks,
        branch.rewound_to_start,
        plan,
    );
    state.collapse_view_chain(&id);
    state.active_id = id;
    state.clear_overlays();
}

pub(super) fn spawn_open_read_only(
    handles: &Handles,
    id: String,
    fallback_error: Option<String>,
    as_child_view: bool,
    generation: u64,
) {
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
                    as_child_view,
                    generation,
                });
            }
            Err(error) => {
                let _ = tx.send(EngineMessage::ConfigWritten(Err(
                    fallback_error.unwrap_or(error)
                )));
            }
        }
    });
}

pub(super) fn spawn_export_transcript(
    state: &AppState,
    handles: &Handles,
    session: String,
    raw_path: Option<String>,
) {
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
    let current_dir = handles.current_dir.clone();
    let home = handles.home().to_path_buf();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = export_transcript_inner(ExportTranscriptRequest {
            workspace_root,
            current_dir,
            home,
            session,
            raw_path,
            runner,
            model_hint,
        })
        .await;
        let _ = tx.send(EngineMessage::ExportFinished(result));
    });
}

struct ExportTranscriptRequest {
    workspace_root: PathBuf,
    current_dir: PathBuf,
    home: PathBuf,
    session: String,
    raw_path: Option<String>,
    runner: Option<std::sync::Arc<lh_core::api::session::SessionRunner>>,
    model_hint: Option<String>,
}

async fn export_transcript_inner(request: ExportTranscriptRequest) -> Result<PathBuf, String> {
    let ExportTranscriptRequest {
        workspace_root,
        current_dir,
        home,
        session,
        raw_path,
        runner,
        model_hint,
    } = request;
    let (blocks, model) = match runner {
        Some(runner) => {
            let blocks = background::load_history_blocks(&runner).await;
            let model = model_hint.unwrap_or_else(|| rust_i18n::t!("app.no_model").to_string());
            (blocks, model)
        }
        None => {
            let (branch, model) =
                open_read_only_inner(&workspace_root, model_hint.as_deref(), &session).await?;
            (branch.blocks, model)
        }
    };
    let markdown = crate::transcript::transcript_markdown(&session, &model, &blocks);
    let path = match raw_path
        .as_deref()
        .map(str::trim)
        .filter(|raw| !raw.is_empty())
    {
        Some(raw) => {
            let candidate = PathBuf::from(raw);
            if candidate.is_absolute() {
                candidate
            } else {
                current_dir.join(candidate)
            }
        }
        None => {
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
            lh_core::api::project_state::user_exports_directory(&home)
                .join(format!("lh-transcript-{name}.md"))
        }
    };
    let write_path = path.clone();
    tokio::task::spawn_blocking(move || {
        lh_core::api::project_state::write_atomic(&write_path, markdown.as_bytes())
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())?;
    Ok(path)
}

pub(super) async fn open_read_only_inner(
    workspace_root: &std::path::Path,
    default_model: Option<&str>,
    id: &str,
) -> Result<(background::LoadedBranch, String), String> {
    let session_id =
        lh_core::api::storage::SessionId::new(id).map_err(|error| error.to_string())?;
    let sessions_dir = lh_core::api::project_state::sessions_directory(workspace_root);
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
    let model = metadata.model.unwrap_or_else(|| {
        default_model
            .unwrap_or(rust_i18n::t!("app.no_model").as_ref())
            .to_owned()
    });
    Ok((
        background::LoadedBranch {
            blocks: background::entries_to_blocks(
                &entries,
                &lh_core::api::project_state::project_state_paths(workspace_root),
            ),
            rewound_to_start,
        },
        model,
    ))
}
