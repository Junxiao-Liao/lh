use rust_i18n::t;

use super::first_user_title;
use crate::{
    app::{
        effect::Effect,
        overlay_input,
        session_open::populate_transcript,
        state::{AppState, EngineMessage, Overlay, SessionState, ToastKind, TurnOutcome},
    },
    composer::{Menu, MenuKind, detect_trigger},
};

pub(super) fn handle(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
    match message {
        EngineMessage::TurnFinished {
            session,
            outcome,
            sandbox_summary,
        } => turn_finished(state, &session, &outcome, sandbox_summary),
        EngineMessage::SubmitFailed {
            session,
            text,
            error,
        } => {
            if let Some(session_state) = state.sessions.get_mut(&session) {
                session_state.queued = session_state.queued.saturating_sub(1);
                session_state.transcript.pop_last_user_if(&text);
            }
            state.set_toast(error, ToastKind::Error);
            Vec::new()
        }
        EngineMessage::SessionsLoaded(listings) => {
            state.push_overlay(Overlay::SessionPicker(crate::sessions::SessionPicker::new(
                listings,
            )));
            Vec::new()
        }
        EngineMessage::ReadOnlyLoaded {
            session,
            blocks,
            rewound_to_start,
            model,
            as_child_view,
            generation,
        } => read_only_loaded(
            state,
            ReadOnlyLoad {
                session,
                blocks,
                rewound_to_start,
                model,
                as_child_view,
                generation,
            },
        ),
        EngineMessage::SessionOpened(_) => Vec::new(),
        EngineMessage::ExportFinished(result) => export_finished(state, result),
        EngineMessage::TreeLoaded {
            entries,
            active_leaf,
            ..
        } => {
            if entries.is_empty() {
                state.set_toast(t!("app.no_turns_to_rewind"), ToastKind::Info);
                return Vec::new();
            }
            state.push_overlay(Overlay::Tree(Box::new(crate::tree::TreeState::new(
                &entries,
                active_leaf,
                &lh_core::api::project_state::project_state_paths(&state.workspace_root),
            ))));
            Vec::new()
        }
        EngineMessage::Rewound {
            session,
            prefill,
            result,
        } => rewound(state, &session, prefill, result),
        EngineMessage::PlanLoaded { entries, .. } => {
            state.push_overlay(Overlay::Plan(Box::new(crate::plans::PlanEditor::new(
                entries,
            ))));
            Vec::new()
        }
        EngineMessage::PlanWritten(result) => plan_written(state, result),
        EngineMessage::BtwDelta { session, text } => {
            if state.active_id == session
                && let Some(Overlay::Btw(overlay)) = state.active_overlay_mut()
            {
                overlay.delta(&text);
            }
            Vec::new()
        }
        EngineMessage::BtwFinished { session, result } => btw_finished(state, &session, result),
        EngineMessage::ContextLoaded { report, totals, .. } => {
            context_loaded(state, report, totals)
        }
        EngineMessage::TaskOutputLoaded { session, output } => {
            task_output_loaded(state, &session, output)
        }
        EngineMessage::CompactionRequested { session, result } => {
            compaction_requested(state, &session, result)
        }
        EngineMessage::FilesLoaded {
            request_id,
            session,
            prefix,
            files,
        } => files_loaded(state, request_id, &session, &prefix, files),
        _ => Vec::new(),
    }
}

fn export_finished(
    state: &mut AppState,
    result: Result<std::path::PathBuf, String>,
) -> Vec<Effect> {
    match result {
        Ok(path) => state.set_toast(
            t!("app.exported", path = path.display().to_string()),
            ToastKind::Success,
        ),
        Err(error) => state.set_toast(
            t!("app.export_failed", detail = error.as_str()),
            ToastKind::Error,
        ),
    }
    Vec::new()
}

fn context_loaded(
    state: &mut AppState,
    report: Result<Box<lh_core::api::session::ContextReport>, String>,
    totals: Option<Box<lh_core::api::session::UsageTotals>>,
) -> Vec<Effect> {
    match report {
        Ok(report) => state.push_overlay(Overlay::Context {
            report,
            totals: totals.map(|t| *t),
            scroll: 0,
        }),
        Err(error) => state.set_toast(error, ToastKind::Error),
    }
    Vec::new()
}

fn task_output_loaded(
    state: &mut AppState,
    session: &str,
    output: Result<crate::tasks::TaskOutput, String>,
) -> Vec<Effect> {
    if state.active_id == session {
        match output {
            Ok(task) => state.push_overlay(Overlay::TaskOutput { task, scroll: 0 }),
            Err(error) => state.set_toast(error, ToastKind::Error),
        }
    }
    Vec::new()
}

struct ReadOnlyLoad {
    session: String,
    blocks: Vec<crate::transcript::Block>,
    rewound_to_start: bool,
    model: String,
    as_child_view: bool,
    generation: u64,
}

fn unfinished_child_note(state: &AppState, child_id: &str) -> Option<String> {
    let child = state
        .sessions
        .values()
        .flat_map(|session| &session.children)
        .find(|child| child.child_id.as_str() == child_id)?;
    let reason = child
        .failure_reason
        .as_deref()
        .map(str::trim)
        .filter(|reason| !reason.is_empty())?;
    Some(
        t!(
            "app.child_unfinished",
            agent = child.agent.as_str(),
            state = child.state.as_str(),
            reason = reason
        )
        .to_string(),
    )
}

fn read_only_loaded(state: &mut AppState, load: ReadOnlyLoad) -> Vec<Effect> {
    if load.as_child_view && load.generation != state.child_view_generation {
        return Vec::new();
    }
    let unfinished_note = load
        .as_child_view
        .then(|| unfinished_child_note(state, &load.session))
        .flatten();
    let refreshing = load.as_child_view && state.active_id == load.session;
    let title = first_user_title(&load.blocks);
    if load.as_child_view && !refreshing {
        state.view_stack.push(state.active_id.clone());
    }
    if !load.as_child_view {
        state.collapse_view_chain(&load.session);
    }
    let session_state = state
        .sessions
        .entry(load.session.clone())
        .or_insert_with(|| SessionState::new(&load.session, &load.model));
    session_state.read_only = true;
    session_state.model = load.model;
    if !title.is_empty() {
        session_state.title = title;
    }
    populate_transcript(
        &mut session_state.transcript,
        load.blocks,
        load.rewound_to_start,
        Vec::new(),
    );
    if let Some(note) = unfinished_note {
        session_state.transcript.push_local_system(note);
    }
    state.active_id = load.session;
    if !refreshing {
        state.clear_overlays();
    }
    Vec::new()
}

fn btw_finished(
    state: &mut AppState,
    session: &str,
    result: Result<lh_core::api::session::SideAnswer, String>,
) -> Vec<Effect> {
    if let Some(session_state) = state.sessions.get_mut(session)
        && let Ok(answer) = &result
        && let Some(usage) = answer.usage
    {
        session_state
            .generation
            .record(usage.output, answer.duration_ms);
    }
    if state.active_id == session
        && let Some(Overlay::Btw(overlay)) = state.active_overlay_mut()
    {
        match result {
            Ok(answer) => overlay.finish(answer.text, None),
            Err(error) => overlay.finish(None, Some(error)),
        }
    }
    Vec::new()
}

fn compaction_requested(
    state: &mut AppState,
    session: &str,
    result: Result<lh_core::api::session::CompactionOutcome, String>,
) -> Vec<Effect> {
    if let Some(session_state) = state.sessions.get_mut(session) {
        session_state.active_slash_runs = session_state.active_slash_runs.saturating_sub(1);
    }
    match result {
        Ok(lh_core::api::session::CompactionOutcome::Pending) => {
            state.set_toast(t!("app.compaction_pending"), ToastKind::Info);
        }
        Ok(lh_core::api::session::CompactionOutcome::NothingToCompact) => {
            state.set_toast(t!("app.nothing_to_compact"), ToastKind::Info);
        }
        Ok(lh_core::api::session::CompactionOutcome::Stopped) => {
            state.set_toast(t!("app.compaction_stopped"), ToastKind::Info);
        }
        Ok(lh_core::api::session::CompactionOutcome::Failed { reason }) => {
            state.set_toast(reason, ToastKind::Error);
        }
        Ok(lh_core::api::session::CompactionOutcome::Compacted { .. }) => {}
        Err(error) => state.set_toast(error, ToastKind::Error),
    }
    Vec::new()
}

fn files_loaded(
    state: &mut AppState,
    request_id: u64,
    session: &str,
    prefix: &str,
    files: Vec<String>,
) -> Vec<Effect> {
    if request_id != state.file_completion_request_id {
        return Vec::new();
    }
    let Some(session_state) = state.sessions.get_mut(session) else {
        return Vec::new();
    };
    let trigger = detect_trigger(&session_state.composer);
    let valid = session_state.menu.as_ref().is_some_and(|menu| {
        menu.kind == MenuKind::Files
            && menu.query == prefix
            && menu.pending_file_request == Some(request_id)
    }) && trigger
        .as_ref()
        .is_some_and(|trigger| trigger.kind == MenuKind::Files && trigger.query == prefix);
    if valid && let Some(trigger) = trigger {
        session_state.menu = Some(Menu::files(files, &trigger));
    }
    Vec::new()
}

fn turn_finished(
    state: &mut AppState,
    session: &str,
    outcome: &TurnOutcome,
    sandbox_summary: Option<String>,
) -> Vec<Effect> {
    if let Some(session_state) = state.sessions.get_mut(session) {
        session_state.running_turn = false;
        session_state.turn_started_ms = None;
        session_state.queued = 0;
        session_state.sandbox_summary = sandbox_summary;
        session_state.transcript.clear_streaming();
        match outcome {
            TurnOutcome::Failed(error) => session_state.transcript.push_local_system(error.clone()),
            TurnOutcome::Interrupted => {
                session_state
                    .transcript
                    .push_local_system(t!("app.interrupted").to_string());
                if state.active_id == session {
                    state
                        .footer
                        .clamp(crate::app::session_event::footer_count(session_state));
                    if state
                        .toast
                        .as_ref()
                        .is_some_and(|toast| toast.expires_at_ms.is_none())
                    {
                        state.toast = None;
                    }
                }
            }
            TurnOutcome::Completed(_) => {}
        }
    }
    overlay_input::prune_closed_interactions(state);
    vec![Effect::EnsureTurn {
        session: session.to_owned(),
    }]
}

fn rewound(
    state: &mut AppState,
    session: &str,
    prefill: Option<String>,
    result: Result<crate::app::event::RewoundTranscript, String>,
) -> Vec<Effect> {
    match result {
        Ok(rewound) => {
            let title = first_user_title(&rewound.blocks);
            if let Some(session_state) = state.sessions.get_mut(session) {
                populate_transcript(
                    &mut session_state.transcript,
                    rewound.blocks,
                    rewound.rewound_to_start,
                    rewound.plan,
                );
                if let Some(text) = prefill {
                    session_state.composer.set_text(&text);
                }
                session_state.ctx_used = None;
                session_state.last_cache_hit = None;
                session_state.has_request = false;
            }
            if state.active_id == session {
                state.drag_selection = None;
                state.screen_selection = None;
            }
            if let Some(session_state) = state.sessions.get_mut(session) {
                session_state.title = title;
            }
            state.set_toast(t!("app.rewound"), ToastKind::Success);
        }
        Err(error) => state.set_toast(error, ToastKind::Error),
    }
    Vec::new()
}

fn plan_written(state: &mut AppState, result: Result<(), String>) -> Vec<Effect> {
    if result.is_ok()
        && let Some(Overlay::Plan(editor)) = state.active_overlay_mut()
    {
        editor.message = Some(t!("app.plan_saved").to_string());
        editor.message_is_error = false;
    }
    if let Err(error) = result {
        if let Some(Overlay::Plan(editor)) = state.active_overlay_mut() {
            editor.message = Some(error);
            editor.message_is_error = true;
        } else {
            state.set_toast(error, ToastKind::Error);
        }
    }
    Vec::new()
}
