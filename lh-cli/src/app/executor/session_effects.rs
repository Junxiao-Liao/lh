use std::sync::Arc;

use lh_core::api::models::ModelStreamEvent;
use lh_core::api::session::{
    ChildSummary, SessionEvent, SessionRunner, TurnLoopError, UserMessage,
};
use rust_i18n::t;
use tokio::sync::mpsc;

use super::open_child_session_effect;
use crate::{
    app::{
        background,
        effect::Effect,
        event::{BtwReply, RewoundTranscript},
        session_open::{open_loaded_session, spawn_open_read_only, spawn_session_open},
        slash_command::fail_command,
        state::{AppState, EngineMessage, PendingSessionAction, SessionState, ToastKind},
    },
    engine::now_ms,
    goal::{GoalAnswer, GoalCommand},
    startup::Handles,
};

pub(super) async fn execute(effect: Effect, state: &mut AppState, handles: &mut Handles) {
    match effect {
        Effect::Submit { session, message } => submit(session, message, handles).await,
        Effect::Interrupt { session } => {
            interrupt(&session, state, handles);
        }
        Effect::OpenSession { id } => Box::pin(open_session(id, state, handles)).await,
        Effect::NewSession => new_session(state, handles),
        Effect::ForkSession { session } => fork_session(session, state, handles),
        Effect::CopyStoppedSession { session } => copy_session(session, true, handles),
        Effect::ShowCopiedSession { id } => Box::pin(show_session(id, state, handles)).await,
        Effect::Rewind {
            session,
            ordinal,
            prefill,
        } => rewind(session, ordinal, prefill, handles),
        Effect::WritePlan { session, entries } => write_plan(&session, entries, handles),
        Effect::SideRequest {
            session,
            question,
            cancel,
        } => side_request(session, question, cancel, handles),
        Effect::RunGoalCommand { session, args } => {
            run_goal_command(session, args, handles).await;
        }
        Effect::OpenChildSession { id } => open_child_session_effect(state, handles, id),
        Effect::ResumeChild { session, child_id } => {
            act_on_child(session, state, handles, |runner| async move {
                runner.resume_child(&child_id, None, true, now_ms()).await
            });
        }
        Effect::StopBackgroundCommand { session, task_id } => {
            if let Some(bridge) = handles.bridges.get(&session) {
                let runner = Arc::clone(bridge.runner());
                tokio::spawn(async move { runner.stop_background_command(&task_id).await });
            }
        }
        Effect::CancelChild { session, child_id } => {
            act_on_child(session, state, handles, |runner| async move {
                runner.cancel_child(&child_id, now_ms()).await
            });
        }
        _ => {}
    }
}

fn interrupt(session: &str, state: &mut AppState, handles: &mut Handles) {
    if let Some(bridge) = handles.bridges.get(session) {
        bridge.interrupt();
        return;
    }
    let Some(actions) = handles.actions_after_open.get_mut(session) else {
        return;
    };
    let Some(session_state) = state.sessions.get_mut(session) else {
        return;
    };
    let (prompts, others) = std::mem::take(actions)
        .into_iter()
        .partition::<Vec<_>, _>(|action| matches!(action, PendingSessionAction::Submit { .. }));
    *actions = others;
    let texts = prompts
        .into_iter()
        .filter_map(|action| match action {
            PendingSessionAction::Submit { message } => Some(message.text),
            _ => None,
        })
        .collect::<Vec<_>>();
    session_state.take_back_prompts(&texts);
    state.clear_interrupting_toast();
}

async fn submit(session: String, message: UserMessage, handles: &mut Handles) {
    if !handles.bridges.contains_key(&session) {
        if let Err(error) = spawn_session_open(
            &session,
            PendingSessionAction::Submit {
                message: message.clone(),
            },
            handles,
        ) {
            let _ = handles.engine_tx.send(EngineMessage::SubmitFailed {
                session,
                text: message.text,
                error,
            });
        }
        return;
    }
    if let Some(bridge) = handles.bridges.get(&session)
        && let Err(error) = bridge.submit(message.clone()).await
    {
        let _ = handles.engine_tx.send(EngineMessage::SubmitFailed {
            session,
            text: message.text,
            error,
        });
    }
}

async fn run_goal_command(session: String, args: String, handles: &mut Handles) {
    let result = if let Some(bridge) = handles.bridges.get(&session) {
        answer_goal_command(bridge, &args).await
    } else {
        let action = PendingSessionAction::RunGoalCommand { args };
        match spawn_session_open(&session, action, handles) {
            Ok(()) => return,
            Err(error) => Err(error),
        }
    };
    let _ = handles
        .engine_tx
        .send(EngineMessage::GoalAnswered { session, result });
}

async fn answer_goal_command(
    bridge: &crate::engine::SessionBridge,
    args: &str,
) -> Result<Option<String>, String> {
    let answer = GoalCommand::parse(args)
        .run(bridge.runner(), now_ms())
        .await
        .map_err(|error| error.to_string())?;
    match answer {
        GoalAnswer::Shown(text) => Ok(Some(text)),
        GoalAnswer::Refused(reason) => Err(reason),
        GoalAnswer::Prompt(prompt) => bridge.submit(prompt).await.map(|()| None),
    }
}

async fn open_session(id: String, state: &mut AppState, handles: &mut Handles) {
    let is_open = handles.bridges.contains_key(&id);
    if !is_open && let Err(error) = handles.find_session(&id) {
        let shown = state.active_id.clone();
        fail_command(state, &shown, "resume", &error);
        return;
    }
    let leaves_session = state.root_session_id() != id;
    if leaves_session && !state.may_leave_running_work("resume") {
        return;
    }
    let is_live = state
        .sessions
        .get(&id)
        .is_some_and(|session| is_open && !session.opening && !session.read_only);
    if is_live && !leaves_session {
        state.show_root_session(id);
        return;
    }
    Box::pin(show_session(id, state, handles)).await;
}

async fn show_session(id: String, state: &mut AppState, handles: &mut Handles) {
    let is_open = handles.bridges.contains_key(&id);
    if state.root_session_id() != id {
        close_session(state.root_session_id(), handles);
        state.show_opening_session(&id, handles.default_model.as_deref());
    }
    if is_open {
        Box::pin(open_loaded_session(id, state, handles)).await;
    } else if let Err(error) = spawn_session_open(&id, PendingSessionAction::OpenHistory, handles) {
        spawn_open_read_only(handles, id, Some(error), false, 0);
    }
}

fn close_session(id: &str, handles: &mut Handles) {
    if let Some(bridge) = handles.bridges.remove(id) {
        tokio::spawn(async move { bridge.close().await });
    }
}

fn new_session(state: &mut AppState, handles: &mut Handles) {
    if !state.may_leave_running_work("new") {
        return;
    }
    close_session(state.root_session_id(), handles);
    let prompts = state
        .sessions
        .get(state.root_session_id())
        .map_or_default(|session| session.composer.history().to_vec());
    state.collapse_view_chain("");
    let id = lh_core::api::storage::SessionId::new_at(now_ms())
        .as_str()
        .to_owned();
    let model = handles
        .default_model
        .clone()
        .unwrap_or_else(|| t!("app.no_model").to_string());
    let mut session = SessionState::new(&id, &model);
    session.composer.fill_history(prompts);
    state.sessions.insert(id.clone(), session);
    background::spawn_measure_context(handles, id.clone(), model);
    state.active_id = id;
    state.clear_overlays();
}

fn fork_session(session: String, state: &mut AppState, handles: &mut Handles) {
    let has_running_work = state.running_work().is_some();
    if !state.may_leave_running_work("fork") {
        return;
    }
    let running = has_running_work
        .then(|| handles.bridges.remove(&session))
        .flatten();
    let Some(bridge) = running else {
        return copy_session(session, has_running_work, handles);
    };
    state.set_sticky_toast(t!("app.interrupting"), ToastKind::Info);
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        bridge.close().await;
        bridge.turn_ended().await;
        let _ = tx.send(EngineMessage::StoppedToFork { session });
    });
}

fn copy_session(source: String, may_leave_work: bool, handles: &Handles) {
    let workspace_root = handles.workspace_root().to_path_buf();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = match lh_core::api::storage::SessionId::new(source.clone()) {
            Ok(id) => lh_core::bootstrap::fork_session(&workspace_root, &id, now_ms())
                .await
                .map(|copy| copy.as_str().to_owned())
                .map_err(|error| error.to_string()),
            Err(error) => Err(error.to_string()),
        };
        let _ = tx.send(EngineMessage::SessionCopied {
            source,
            may_leave_work,
            result,
        });
    });
}

fn rewind(
    session: String,
    ordinal: Option<lh_core::api::session::EntryOrdinal>,
    prefill: Option<String>,
    handles: &Handles,
) {
    let runner = handles
        .bridges
        .get(&session)
        .map(|bridge| std::sync::Arc::clone(bridge.runner()));
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = match runner {
            Some(runner) => match runner.set_active_leaf(ordinal, now_ms()).await {
                Ok(()) => {
                    let (branch, plan) =
                        tokio::join!(background::load_active_branch(&runner), runner.plan(),);
                    Ok(RewoundTranscript {
                        branch,
                        plan: plan.unwrap_or_default(),
                    })
                }
                Err(error) => Err(error.to_string()),
            },
            None => Err(t!("app.no_active_session").to_string()),
        };
        let _ = tx.send(EngineMessage::Rewound {
            session,
            prefill,
            result,
        });
    });
}

fn write_plan(session: &str, entries: Vec<lh_core::api::session::PlanEntry>, handles: &Handles) {
    let runner = handles
        .bridges
        .get(session)
        .map(|bridge| std::sync::Arc::clone(bridge.runner()));
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = match runner {
            Some(runner) => runner
                .set_plan(entries, now_ms())
                .await
                .map_err(|error| error.to_string()),
            None => Err(t!("app.no_active_session").to_string()),
        };
        let _ = tx.send(EngineMessage::PlanWritten(result));
    });
}

fn side_request(
    session: String,
    question: String,
    cancel: tokio_util::sync::CancellationToken,
    handles: &mut Handles,
) {
    if !handles.bridges.contains_key(&session) {
        if let Err(error) = spawn_session_open(
            &session,
            PendingSessionAction::SideRequest { question, cancel },
            handles,
        ) {
            let _ = handles.engine_tx.send(EngineMessage::BtwReplied {
                session,
                reply: BtwReply::Finished(Err(error)),
            });
        }
        return;
    }
    let Some(bridge) = handles.bridges.get(&session) else {
        return;
    };
    let runner = std::sync::Arc::clone(bridge.runner());
    let engine_tx = handles.engine_tx.clone();
    let (delta_tx, mut delta_rx) = mpsc::unbounded_channel::<ModelStreamEvent>();
    let forward_session = session.clone();
    let forward_tx = engine_tx.clone();
    tokio::spawn(async move {
        while let Some(event) = delta_rx.recv().await {
            let reply = match event {
                ModelStreamEvent::TextDelta(text) => BtwReply::Text(text),
                ModelStreamEvent::AnswerRestarted => BtwReply::Restarted,
                _ => continue,
            };
            let _ = forward_tx.send(EngineMessage::BtwReplied {
                session: forward_session.clone(),
                reply,
            });
        }
    });
    tokio::spawn(async move {
        let mut clock = now_ms;
        let result = runner
            .side_request(&question, delta_tx, cancel, &mut clock)
            .await
            .map_err(|error| error.to_string());
        let _ = engine_tx.send(EngineMessage::BtwReplied {
            session,
            reply: BtwReply::Finished(result),
        });
    });
}

fn act_on_child<Action, Outcome>(
    session: String,
    state: &mut AppState,
    handles: &Handles,
    action: Action,
) where
    Action: FnOnce(Arc<SessionRunner>) -> Outcome,
    Outcome: Future<Output = Result<ChildSummary, TurnLoopError>> + Send + 'static,
{
    let Some(bridge) = handles.bridges.get(&session) else {
        state.set_toast(t!("app.no_active_session"), ToastKind::Warning);
        return;
    };
    let outcome = action(Arc::clone(bridge.runner()));
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        if let Err(error) = outcome.await {
            let _ = tx.send(EngineMessage::Session {
                session,
                event: SessionEvent::SystemNotice {
                    message: error.to_string(),
                },
            });
        }
    });
}
