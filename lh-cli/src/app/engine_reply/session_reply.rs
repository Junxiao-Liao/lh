use crate::ui::TextScroll;
use lh_core::api::dynamic_workflows::DynamicWorkflowAgentState;
use rust_i18n::t;

use crate::{
    app::{
        background::LoadedTree,
        effect::Effect,
        event::{BtwReply, MeasuredContext, ReadOnlySession},
        session_open::{refresh_branch, show_branch},
        slash_command::{fail_command, refuse_command},
        state::{AppState, EngineMessage, Overlay, SessionState, ToastKind, TurnOutcome},
    },
    composer::{Menu, MenuKind, detect_trigger},
    paths::short_path,
    transcript::Block,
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
        EngineMessage::ReadOnlyLoaded(Ok(load)) => read_only_loaded(state, load),
        EngineMessage::ReadOnlyLoaded(Err(error)) => {
            if let Some(session) = state.active_session_mut() {
                session.opening = false;
            }
            state.set_toast(error, ToastKind::Error);
            Vec::new()
        }
        EngineMessage::SessionOpened(_) | EngineMessage::ExtensionsReloaded(_) => Vec::new(),
        EngineMessage::StoppedToFork { session } => {
            vec![Effect::CopyStoppedSession { session }]
        }
        EngineMessage::SessionCopied {
            source,
            may_leave_work,
            result,
        } => session_copied(state, &source, may_leave_work, result),
        EngineMessage::ExportFinished(result) => export_finished(state, result),
        EngineMessage::TreeLoaded(tree) => tree_loaded(state, tree),
        EngineMessage::Rewound {
            session,
            prefill,
            result,
        } => rewound(state, &session, prefill, result),
        EngineMessage::PlanLoaded(plan) => {
            match plan {
                Ok(entries) => state.push_overlay(Overlay::Plan(Box::new(
                    crate::plans::PlanEditor::new(entries),
                ))),
                Err(error) => state.set_toast(error, ToastKind::Error),
            }
            Vec::new()
        }
        EngineMessage::PlanWritten(result) => plan_written(state, result),
        EngineMessage::BtwReplied { session, reply } => btw_replied(state, &session, reply),
        EngineMessage::ContextMeasured {
            session,
            model,
            measured,
        } => {
            if let Some(session_state) = state.sessions.get_mut(&session)
                && session_state.model == model
            {
                show_measured_context(session_state, measured);
            }
            Vec::new()
        }
        EngineMessage::ContextLoaded { report, totals } => context_loaded(state, report, totals),
        EngineMessage::TaskOutputLoaded { session, output } => {
            task_output_loaded(state, &session, output)
        }
        EngineMessage::TaskOutputRefreshed(task) => {
            task_output_refreshed(state, task);
            Vec::new()
        }
        EngineMessage::CompactionRequested { session, result } => {
            compaction_requested(state, &session, result)
        }
        EngineMessage::GoalAnswered { session, result } => {
            goal_answered(state, &session, result);
            Vec::new()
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

fn session_copied(
    state: &mut AppState,
    source: &str,
    may_leave_work: bool,
    result: Result<String, String>,
) -> Vec<Effect> {
    let is_still_shown = state.active_id == source || state.root_session_id() == source;
    let may_leave = may_leave_work || state.running_work().is_none();
    match result {
        Ok(id) if is_still_shown && may_leave => {
            state.set_toast(t!("app.session_copied"), ToastKind::Success);
            vec![Effect::ShowCopiedSession { id }]
        }
        Ok(_) => {
            state.set_toast(t!("app.session_copied_elsewhere"), ToastKind::Success);
            Vec::new()
        }
        Err(error) => {
            state.set_toast(error, ToastKind::Error);
            Vec::new()
        }
    }
}

fn goal_answered(state: &mut AppState, session: &str, result: Result<Option<String>, String>) {
    match result {
        Ok(Some(text)) => {
            if let Some(session) = state.sessions.get_mut(session) {
                session.transcript.push_message(text);
            }
        }
        Ok(None) => {}
        Err(reason) => refuse_command(state, session, "goal", &reason),
    }
}

fn tree_loaded(state: &mut AppState, tree: LoadedTree) -> Vec<Effect> {
    if !tree.entries.is_empty() {
        state.push_overlay(Overlay::Tree(Box::new(crate::tree::TreeState::new(
            &tree.entries,
            tree.active_leaf,
            &lh_core::api::project_state::project_state_paths(&state.workspace_root),
        ))));
    } else if tree.problem.is_none() {
        state.set_toast(t!("app.no_turns_to_rewind"), ToastKind::Info);
    }
    if let Some(problem) = tree.problem {
        state.set_toast(problem, ToastKind::Error);
    }
    Vec::new()
}

fn export_finished(
    state: &mut AppState,
    result: Result<std::path::PathBuf, String>,
) -> Vec<Effect> {
    match result {
        Ok(path) => {
            let shown = short_path(&path, &state.workspace_root, &state.home);
            state.set_toast(t!("app.exported", path = shown), ToastKind::Success);
        }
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
            scroll: TextScroll::default(),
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
            Ok(task) => state.push_overlay(Overlay::TaskOutput {
                task,
                scroll: TextScroll::at_end(),
            }),
            Err(error) => state.set_toast(error, ToastKind::Error),
        }
    }
    Vec::new()
}

fn task_output_refreshed(state: &mut AppState, refreshed: crate::tasks::TaskOutput) {
    if let Some(Overlay::TaskOutput { task, .. }) = state.active_overlay_mut()
        && task.summary.task_id == refreshed.summary.task_id
    {
        *task = refreshed;
    }
}

fn unfinished_child_note(state: &AppState, child_id: &str) -> Option<String> {
    let subagent = state
        .sessions
        .values()
        .flat_map(|session| &session.children)
        .find(|child| child.child_id.as_str() == child_id)
        .map(|child| {
            let reason = child.failure_reason.as_deref();
            (child.agent.as_str(), child.state.as_str(), reason)
        });
    let workflow_agent = || {
        let agent = state.shown_workflow_agent(child_id)?;
        let is_unfinished = agent.summary.state != DynamicWorkflowAgentState::Completed;
        let report = agent.report.as_deref().filter(|_| is_unfinished);
        let state = agent.summary.state.as_str();
        Some((agent.summary.agent.as_str(), state, report))
    };
    let (agent, child_state, reason) = subagent.or_else(workflow_agent)?;
    let reason = reason.map(str::trim).filter(|reason| !reason.is_empty())?;
    Some(
        t!(
            "app.child_unfinished",
            agent = agent,
            state = child_state,
            reason = reason
        )
        .to_string(),
    )
}

fn read_only_loaded(state: &mut AppState, mut load: ReadOnlySession) -> Vec<Effect> {
    let left_meanwhile = if load.as_child_view {
        load.generation != state.child_view_generation
    } else {
        load.session != state.root_session_id()
    };
    if left_meanwhile {
        return Vec::new();
    }
    if load.as_child_view && state.is_running_child(&load.session) {
        crate::transcript::show_as_running(&mut load.branch.blocks);
    }
    let unfinished_note = load
        .as_child_view
        .then(|| unfinished_child_note(state, &load.session))
        .flatten();
    let refreshing = load.as_child_view && state.active_id == load.session;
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
    session_state.opening = false;
    session_state.model = load.model;
    let extra = unfinished_note
        .map(|text| Block::Message {
            text,
            is_error: true,
        })
        .into_iter()
        .collect();
    if refreshing {
        refresh_branch(session_state, load.branch, Vec::new(), extra);
    } else {
        show_branch(session_state, load.branch, Vec::new());
        for block in extra {
            session_state.transcript.push(block);
        }
    }
    state.active_id = load.session;
    if !refreshing {
        let covered = std::mem::take(&mut state.overlay_stack);
        if load.as_child_view && matches!(covered.last(), Some(Overlay::DynamicWorkflow(_))) {
            state.overlays_behind_child_view = covered;
            state.footer.exit();
        }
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
            fail_command(state, session, "compact", &reason);
        }
        Ok(lh_core::api::session::CompactionOutcome::Compacted { .. }) => {}
        Err(error) => fail_command(state, session, "compact", &error),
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
            TurnOutcome::Completed => {}
        }
    }
    if state.active_id == session {
        state.clear_interrupting_toast();
    }
    vec![
        Effect::MeasureContext {
            session: session.to_owned(),
        },
        Effect::EnsureTurn {
            session: session.to_owned(),
        },
        Effect::RunWaitingSubtask {
            session: session.to_owned(),
        },
    ]
}

fn show_measured_context(session_state: &mut SessionState, measured: MeasuredContext) {
    session_state.effort_levels = measured.effort_levels;
    if let Some(usage) = measured.usage {
        session_state.ctx_window = usage.window;
        session_state.ctx_used = usage.tokens.or(session_state.ctx_used);
    }
    if let Some(mask) = measured.masked_outputs {
        session_state.transcript.mark_masked_outputs(&mask);
    }
}

fn rewound(
    state: &mut AppState,
    session: &str,
    prefill: Option<String>,
    result: Result<crate::app::event::RewoundTranscript, String>,
) -> Vec<Effect> {
    match result {
        Ok(rewound) => {
            if let Some(session_state) = state.sessions.get_mut(session) {
                show_branch(session_state, rewound.branch, rewound.plan);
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
            state.set_toast(t!("app.rewound"), ToastKind::Success);
            vec![Effect::MeasureContext {
                session: session.to_owned(),
            }]
        }
        Err(error) => {
            state.set_toast(error, ToastKind::Error);
            Vec::new()
        }
    }
}

fn plan_written(state: &mut AppState, result: Result<(), String>) -> Vec<Effect> {
    if let Err(error) = result {
        if let Some(Overlay::Plan(editor)) = state.active_overlay_mut() {
            editor.message = Some(error);
        } else {
            state.set_toast(error, ToastKind::Error);
        }
    }
    Vec::new()
}
