use lh_core::api::dynamic_workflows::{
    DynamicWorkflowFile, DynamicWorkflowOutcome, DynamicWorkflowRunDetails,
    DynamicWorkflowRunOverview,
};
use rust_i18n::t;

use crate::{
    app::{
        effect::Effect,
        slash_command::split_first_token,
        state::{AppState, EngineMessage, Overlay, ToastKind},
    },
    dynamic_workflows::DynamicWorkflowFlow,
    paths::short_path,
};

pub(super) fn handle(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
    match message {
        EngineMessage::DynamicWorkflowsLoaded {
            files,
            runs,
            direct_args,
        } => return loaded(state, files, runs, direct_args.as_deref()),
        EngineMessage::DynamicWorkflowRunsRefreshed { session, runs } => {
            if state.root_session_id() == session
                && let Some(Overlay::DynamicWorkflow(flow)) = workflow_overlay_mut(state)
            {
                flow.refresh_runs(runs);
            }
        }
        EngineMessage::DynamicWorkflowRunLoaded { session, result } => {
            if state.active_id == session {
                run_loaded(state, result);
            }
        }
        EngineMessage::DynamicWorkflowRunRefreshed { session, run } => {
            if state.root_session_id() == session
                && let Some(Overlay::DynamicWorkflow(flow)) = workflow_overlay_mut(state)
                && let Some(view) = &mut flow.run
                && view.details.overview.run_id == run.overview.run_id
            {
                view.refresh(*run);
            }
        }
        EngineMessage::DynamicWorkflowScriptSaved(result) => script_saved(state, result),
        EngineMessage::DynamicWorkflowFinished { session, result } => {
            finished(state, &session, result);
        }
        _ => {}
    }
    Vec::new()
}

fn workflow_overlay_mut(state: &mut AppState) -> Option<&mut Overlay> {
    if state.overlay_stack.is_empty() {
        state.overlays_behind_child_view.last_mut()
    } else {
        state.overlay_stack.last_mut()
    }
}

fn loaded(
    state: &mut AppState,
    files: Vec<DynamicWorkflowFile>,
    runs: Vec<DynamicWorkflowRunOverview>,
    direct_args: Option<&str>,
) -> Vec<Effect> {
    let mut flow = DynamicWorkflowFlow::new(files, runs);
    if let Some((name, arguments)) = direct_args.and_then(split_first_token) {
        match flow
            .files
            .iter()
            .find(|file| file.name.eq_ignore_ascii_case(name))
        {
            Some(file) => {
                return vec![Effect::RunDynamicWorkflow {
                    session: state.active_id.clone(),
                    name: file.name.clone(),
                    path: file.path.clone(),
                    origin: file.origin,
                    arguments: arguments.to_owned(),
                }];
            }
            None => flow.list.search_for(name),
        }
    }
    state.push_overlay(Overlay::DynamicWorkflow(Box::new(flow)));
    Vec::new()
}

fn run_loaded(state: &mut AppState, result: Result<Box<DynamicWorkflowRunDetails>, String>) {
    match (result, state.active_overlay_mut()) {
        (Ok(run), Some(Overlay::DynamicWorkflow(flow))) => flow.open_run(*run),
        (Ok(run), None) => state.push_overlay(Overlay::DynamicWorkflow(Box::new(
            DynamicWorkflowFlow::on_run(*run),
        ))),
        (Ok(_), Some(_)) => {}
        (Err(error), _) => state.set_toast(error, ToastKind::Error),
    }
}

fn script_saved(state: &mut AppState, result: Result<std::path::PathBuf, String>) {
    let result = result.map(|path| {
        let path = short_path(&path, &state.workspace_root, &state.home);
        t!("dynamic_workflow.saved", path = path).to_string()
    });
    if let Some(Overlay::DynamicWorkflow(flow)) = state.active_overlay_mut()
        && let Some(run) = &mut flow.run
    {
        run.saved(result);
        return;
    }
    match result {
        Ok(text) => state.set_toast(text, ToastKind::Success),
        Err(error) => state.set_toast(error, ToastKind::Error),
    }
}

fn finished(state: &mut AppState, session: &str, result: Result<DynamicWorkflowOutcome, String>) {
    let Some(session_state) = state.sessions.get_mut(session) else {
        return;
    };
    session_state.active_slash_runs = session_state.active_slash_runs.saturating_sub(1);
    match result {
        Ok(outcome) => {
            let run_state = crate::dynamic_workflows::run_state_name(outcome.state);
            let name = crate::ui::on_one_line(&outcome.name);
            let text = match outcome.result {
                Some(result) => t!(
                    "app.dynamic_workflow_result",
                    name = name,
                    state = run_state,
                    result = result
                ),
                None => t!("app.dynamic_workflow_ended", name = name, state = run_state),
            };
            session_state.transcript.push_message(text.into_owned());
        }
        Err(error) => {
            session_state.transcript.push_error(error);
            session_state.give_back_command("dynamic-workflow");
        }
    }
}
