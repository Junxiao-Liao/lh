use rust_i18n::t;

use super::first_user_title;
use crate::{
    app::{
        effect::Effect,
        event::BtwReply,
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
                session_state.take_back_prompts(&[text]);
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
        EngineMessage::BtwReplied { session, reply } => btw_replied(state, &session, reply),
        EngineMessage::ContextMeasured { session, usage } => {
            if let Some(session_state) = state.sessions.get_mut(&session) {
                session_state.ctx_window = usage.window;
                session_state.ctx_used = usage.tokens.or(session_state.ctx_used);
            }
            Vec::new()
        }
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

fn read_only_loaded(state: &mut AppState, mut load: ReadOnlyLoad) -> Vec<Effect> {
    if load.as_child_view && load.generation != state.child_view_generation {
        return Vec::new();
    }
    if load.as_child_view && state.is_running_child(&load.session) {
        crate::transcript::show_as_running(&mut load.blocks);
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
        session_state.transcript.push_error(note);
    }
    state.active_id = load.session;
    if !refreshing {
        state.clear_overlays();
    }
    Vec::new()
}

fn btw_replied(state: &mut AppState, session: &str, reply: BtwReply) -> Vec<Effect> {
    if let Some(session_state) = state.sessions.get_mut(session)
        && let BtwReply::Finished(Ok(answer)) = &reply
        && let Some(usage) = answer.usage
    {
        session_state
            .generation
            .record(usage.output, answer.duration_ms);
    }
    if state.active_id == session
        && let Some(Overlay::Btw(overlay)) = state.active_overlay_mut()
    {
        match reply {
            BtwReply::Text(text) => overlay.delta(&text),
            BtwReply::Restarted => overlay.answer.clear(),
            BtwReply::Finished(Ok(answer)) => overlay.finish(answer.text, None),
            BtwReply::Finished(Err(error)) => overlay.finish(None, Some(error)),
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
        session_state.running_compactions = session_state.running_compactions.saturating_sub(1);
    }
    match result {
        Ok(lh_core::api::session::CompactionOutcome::Pending) => {
            state.set_toast(t!("app.compaction_pending"), ToastKind::Info);
        }
        Ok(lh_core::api::session::CompactionOutcome::NothingToCompact) => {
            state.set_toast(t!("app.nothing_to_compact"), ToastKind::Info);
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
        session_state.sandbox_summary = sandbox_summary;
        match outcome {
            TurnOutcome::Failed(error) => {
                session_state.transcript.stop_unfinished_blocks();
                session_state.transcript.push_error(error.clone());
            }
            TurnOutcome::Interrupted => {
                if !session_state.transcript.stop_unfinished_blocks() {
                    session_state
                        .transcript
                        .push_message(t!("app.interrupted").to_string());
                }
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
    if state.active_id == session {
        state.clear_interrupting_toast();
    }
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
