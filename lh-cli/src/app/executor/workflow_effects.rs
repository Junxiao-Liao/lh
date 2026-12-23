use rust_i18n::t;

use super::begin_slash_run;
use crate::{
    app::{
        effect::Effect,
        session_open::spawn_session_open,
        state::{AppState, EngineMessage, PendingSessionAction, ToastKind},
    },
    engine::now_ms,
    startup::Handles,
};

pub(super) fn execute(effect: Effect, state: &mut AppState, handles: &mut Handles) {
    match effect {
        Effect::RunSubtask {
            session,
            agent,
            task,
        } => run_subtask(session, agent, task, state, handles),
        Effect::RunDynamicWorkflow {
            session,
            name,
            path,
            origin,
            arguments,
        } => run_dynamic_workflow(session, name, path, origin, arguments, state, handles),
        Effect::RunDeepResearch { session, launch } => {
            run_deep_research(session, launch, state, handles);
        }
        _ => {}
    }
}

fn run_subtask(
    session: String,
    agent: String,
    task: String,
    state: &mut AppState,
    handles: &mut Handles,
) {
    if !handles.bridges.contains_key(&session) {
        if let Err(error) = spawn_session_open(
            &session,
            PendingSessionAction::RunSubtask { agent, task },
            handles,
        ) {
            state.set_toast(error, ToastKind::Error);
        }
        return;
    }
    let Some(bridge) = handles.bridges.get(&session) else {
        return;
    };
    begin_slash_run(state, &session, bridge);
    let runner = std::sync::Arc::clone(bridge.runner());
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = runner
            .request_subtask(
                lh_core::api::session::SubtaskRequest {
                    agent,
                    task,
                    label: None,
                    model: None,
                },
                now_ms(),
            )
            .await
            .map(Box::new)
            .map_err(|error| error.to_string());
        let _ = tx.send(EngineMessage::SubtaskFinished { session, result });
    });
}

fn run_dynamic_workflow(
    session: String,
    name: String,
    path: std::path::PathBuf,
    origin: lh_core::api::dynamic_workflows::DynamicWorkflowOrigin,
    arguments: String,
    state: &mut AppState,
    handles: &mut Handles,
) {
    if !handles.bridges.contains_key(&session) {
        if let Err(error) = spawn_session_open(
            &session,
            PendingSessionAction::RunDynamicWorkflow {
                name,
                path,
                origin,
                arguments,
            },
            handles,
        ) {
            state.set_toast(error, ToastKind::Error);
        }
        return;
    }
    let Some(bridge) = handles.bridges.get(&session) else {
        return;
    };
    begin_slash_run(state, &session, bridge);
    let runner = std::sync::Arc::clone(bridge.runner());
    let tx = handles.engine_tx.clone();
    let trust_store = handles.project_trust().clone();
    let (arguments, budget_tokens) = parse_dynamic_workflow_arguments(&arguments);
    state.set_sticky_toast(
        t!(
            "app.dynamic_workflow_progress",
            name = name.as_str(),
            phase = ""
        ),
        ToastKind::Info,
    );
    tokio::spawn(async move {
        let file = lh_core::api::dynamic_workflows::DynamicWorkflowFile {
            name: name.clone(),
            path,
            origin,
        };
        let source = match tokio::task::spawn_blocking(move || {
            lh_core::api::dynamic_workflows::read_dynamic_workflow_source(&file)
        })
        .await
        {
            Ok(Ok(source)) => source,
            Ok(Err(error)) => {
                let _ = tx.send(EngineMessage::DynamicWorkflowFinished {
                    session,
                    result: Err(error.to_string()),
                });
                return;
            }
            Err(error) => {
                let _ = tx.send(EngineMessage::DynamicWorkflowFinished {
                    session,
                    result: Err(error.to_string()),
                });
                return;
            }
        };
        if origin == lh_core::api::dynamic_workflows::DynamicWorkflowOrigin::Project {
            let decider = crate::engine::InteractiveTrustDecider {
                engine_tx: tx.clone(),
            };
            match lh_core::api::dynamic_workflows::ensure_dynamic_workflow_trusted(
                &trust_store,
                &decider,
                &name,
                &source,
                now_ms(),
            )
            .await
            {
                Ok(true) => {}
                Ok(false) => {
                    let _ = tx.send(EngineMessage::DynamicWorkflowFinished {
                        session,
                        result: Err(
                            t!("app.dynamic_workflow_trust_refused", name = name.as_str())
                                .to_string(),
                        ),
                    });
                    return;
                }
                Err(error) => {
                    let _ = tx.send(EngineMessage::DynamicWorkflowFinished {
                        session,
                        result: Err(error.to_string()),
                    });
                    return;
                }
            }
        }
        let result = runner
            .run_dynamic_workflow(
                lh_core::api::session::DynamicWorkflowRequest {
                    name,
                    origin,
                    script: source,
                    arguments,
                    budget_tokens,
                    resume: None,
                },
                now_ms(),
            )
            .await
            .map_err(|error| error.to_string());
        let _ = tx.send(EngineMessage::DynamicWorkflowFinished { session, result });
    });
}

fn run_deep_research(
    session: String,
    launch: Box<lh_core::api::deep_research::DeepResearchLaunch>,
    state: &mut AppState,
    handles: &mut Handles,
) {
    if !handles.bridges.contains_key(&session) {
        if let Err(error) = spawn_session_open(
            &session,
            PendingSessionAction::RunDeepResearch { launch },
            handles,
        ) {
            state.set_toast(error, ToastKind::Error);
        }
        return;
    }
    let Some(bridge) = handles.bridges.get(&session) else {
        return;
    };
    begin_slash_run(state, &session, bridge);
    let runner = std::sync::Arc::clone(bridge.runner());
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = runner
            .run_deep_research(*launch, now_ms())
            .await
            .map(Box::new)
            .map_err(|error| error.to_string());
        let _ = tx.send(EngineMessage::DeepResearchFinished { session, result });
    });
}

fn parse_dynamic_workflow_arguments(text: &str) -> (serde_json::Value, Option<u64>) {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return (serde_json::Value::Null, None);
    }
    if let Ok(mut value) = serde_json::from_str::<serde_json::Value>(trimmed)
        && value.is_object()
    {
        let budget = value
            .get("budget_tokens")
            .and_then(serde_json::Value::as_u64)
            .filter(|budget| *budget > 0);
        if budget.is_some() {
            value
                .as_object_mut()
                .map(|object| object.remove("budget_tokens"));
        }
        return (value, budget);
    }
    (serde_json::json!({ "text": trimmed }), None)
}
