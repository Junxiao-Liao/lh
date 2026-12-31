use std::sync::Arc;

use lh_core::api::{
    dynamic_workflows::{DynamicWorkflowOrigin, DynamicWorkflowRunId},
    session::{DynamicWorkflowRequest, SessionRunner},
};
use rust_i18n::t;

use super::begin_slash_run;
use crate::{
    app::{
        effect::Effect,
        state::{AppState, EngineMessage},
    },
    engine::now_ms,
    startup::Handles,
};

pub(super) fn execute(effect: Effect, state: &mut AppState, handles: &Handles) {
    match effect {
        Effect::LoadDynamicWorkflows {
            session,
            direct_args,
        } => load_all(&session, direct_args, handles),
        Effect::RefreshDynamicWorkflowRuns { session } => refresh_runs(session, handles),
        Effect::OpenDynamicWorkflowRun { session, run_id } => {
            let runner = runner_of(&session, handles);
            let tx = handles.engine_tx.clone();
            tokio::spawn(async move {
                let result = match runner {
                    Some(runner) => load_run(&runner, &run_id).await,
                    None => Err(t!("app.no_active_session").to_string()),
                };
                let _ = tx.send(EngineMessage::DynamicWorkflowRunLoaded { session, result });
            });
        }
        Effect::RefreshDynamicWorkflowRun { session, run_id } => {
            let Some(runner) = runner_of(&session, handles) else {
                return;
            };
            let tx = handles.engine_tx.clone();
            tokio::spawn(async move {
                if let Ok(run) = load_run(&runner, &run_id).await {
                    let _ = tx.send(EngineMessage::DynamicWorkflowRunRefreshed { session, run });
                }
            });
        }
        Effect::StopDynamicWorkflow {
            session,
            run_id,
            agent,
        } => {
            if let Some(runner) = runner_of(&session, handles) {
                match agent {
                    Some(start_order) => runner.stop_dynamic_workflow_agent(&run_id, start_order),
                    None => runner.stop_dynamic_workflow(&run_id),
                };
            }
        }
        Effect::ResumeDynamicWorkflow { session, run_id } => {
            resume(session, run_id, state, handles);
        }
        Effect::SaveDynamicWorkflowScript { name, script } => {
            let home = handles.home().to_path_buf();
            let workspace_root = handles.workspace_root().to_path_buf();
            let tx = handles.engine_tx.clone();
            tokio::task::spawn_blocking(move || {
                let result = lh_core::api::dynamic_workflows::save_dynamic_workflow_script(
                    &home,
                    &workspace_root,
                    name.trim(),
                    &script,
                )
                .map_err(|error| error.to_string());
                let _ = tx.send(EngineMessage::DynamicWorkflowScriptSaved(result));
            });
        }
        _ => {}
    }
}

fn runner_of(session: &str, handles: &Handles) -> Option<Arc<SessionRunner>> {
    let bridge = handles.bridges.get(session)?;
    Some(Arc::clone(bridge.runner()))
}

fn load_all(session: &str, direct_args: Option<String>, handles: &Handles) {
    let runner = runner_of(session, handles);
    let home = handles.home().to_path_buf();
    let workspace_root = handles.workspace_root().to_path_buf();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let files = tokio::task::spawn_blocking(move || {
            lh_core::api::dynamic_workflows::discover_dynamic_workflows(&home, &workspace_root)
        });
        let runs = async {
            match runner {
                Some(runner) => runner.dynamic_workflow_runs().await.unwrap_or_default(),
                None => Vec::new(),
            }
        };
        let (files, runs) = tokio::join!(files, runs);
        let _ = tx.send(EngineMessage::DynamicWorkflowsLoaded {
            files: files.unwrap_or_default(),
            runs,
            direct_args,
        });
    });
}

fn refresh_runs(session: String, handles: &Handles) {
    let Some(runner) = runner_of(&session, handles) else {
        return;
    };
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        if let Ok(runs) = runner.dynamic_workflow_runs().await {
            let _ = tx.send(EngineMessage::DynamicWorkflowRunsRefreshed { session, runs });
        }
    });
}

async fn load_run(
    runner: &SessionRunner,
    run_id: &DynamicWorkflowRunId,
) -> Result<Box<lh_core::api::dynamic_workflows::DynamicWorkflowRunDetails>, String> {
    runner
        .dynamic_workflow_run(run_id)
        .await
        .map_err(|error| error.to_string())?
        .map(Box::new)
        .ok_or_else(|| t!("app.dynamic_workflow_gone").to_string())
}

fn resume(session: String, run_id: DynamicWorkflowRunId, state: &mut AppState, handles: &Handles) {
    let Some(bridge) = handles.bridges.get(&session) else {
        return;
    };
    begin_slash_run(state, &session, bridge);
    let runner = Arc::clone(bridge.runner());
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let request = DynamicWorkflowRequest {
            name: String::new(),
            origin: DynamicWorkflowOrigin::User,
            script: String::new(),
            arguments: serde_json::Value::Null,
            budget_tokens: None,
            resume: Some(run_id),
        };
        let result = runner
            .run_dynamic_workflow(request, now_ms())
            .await
            .map_err(|error| error.to_string());
        let _ = tx.send(EngineMessage::DynamicWorkflowFinished { session, result });
    });
}
