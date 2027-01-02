mod auth_ext_reply;
mod config_reply;
mod model_reply;
mod overlay_reply;
mod session_reply;
mod workflow_reply;

pub(super) use config_reply::show_config_message;

use super::{
    effect::Effect,
    session_event::apply_session_event,
    state::{AppState, EngineMessage},
};

pub(super) fn handle_engine(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
    match message {
        EngineMessage::Session { session, event } => apply_session_event(state, &session, event),
        EngineMessage::TurnFinished { .. }
        | EngineMessage::SubmitFailed { .. }
        | EngineMessage::SessionsLoaded(_)
        | EngineMessage::ReadOnlyLoaded(_)
        | EngineMessage::SessionOpened(_)
        | EngineMessage::ExtensionsReloaded(_)
        | EngineMessage::StoppedToFork { .. }
        | EngineMessage::SessionCopied { .. }
        | EngineMessage::ExportFinished(_)
        | EngineMessage::TreeLoaded(_)
        | EngineMessage::Rewound { .. }
        | EngineMessage::PlanLoaded(_)
        | EngineMessage::PlanWritten(_)
        | EngineMessage::BtwReplied { .. }
        | EngineMessage::ContextMeasured { .. }
        | EngineMessage::ContextLoaded { .. }
        | EngineMessage::TaskOutputLoaded { .. }
        | EngineMessage::TaskOutputRefreshed(_)
        | EngineMessage::CompactionRequested { .. }
        | EngineMessage::GoalAnswered { .. }
        | EngineMessage::FilesLoaded { .. } => session_reply::handle(state, message),
        EngineMessage::CpuProfileFinished(outcome) => {
            crate::cpu_profile::show_outcome(state, outcome);
            Vec::new()
        }
        EngineMessage::Approval { .. }
        | EngineMessage::Question { .. }
        | EngineMessage::TrustPrompt { .. }
        | EngineMessage::AgentsLoaded { .. }
        | EngineMessage::SkillsLoaded(_)
        | EngineMessage::SkillLoaded { .. }
        | EngineMessage::SubtaskFinished { .. } => overlay_reply::handle(state, message),
        EngineMessage::DynamicWorkflowsLoaded { .. }
        | EngineMessage::DynamicWorkflowRunsRefreshed { .. }
        | EngineMessage::DynamicWorkflowRunLoaded { .. }
        | EngineMessage::DynamicWorkflowRunRefreshed { .. }
        | EngineMessage::DynamicWorkflowScriptSaved(_)
        | EngineMessage::DynamicWorkflowFinished { .. } => workflow_reply::handle(state, message),
        EngineMessage::ModelsLoaded(_) | EngineMessage::ModelSet { .. } => {
            model_reply::handle(state, message)
        }
        EngineMessage::ConfigLoaded { .. }
        | EngineMessage::ConfigWritten(_)
        | EngineMessage::GrantRevoked(_) => config_reply::handle(state, message),
        EngineMessage::CustomProviderCreated { .. }
        | EngineMessage::StarterExtensionCreated { .. }
        | EngineMessage::ExtensionInstalled { .. }
        | EngineMessage::SubscriptionUrl { .. }
        | EngineMessage::SubscriptionDone { .. }
        | EngineMessage::CredentialStored { .. }
        | EngineMessage::CredentialRemoved { .. }
        | EngineMessage::ProvidersRefreshed(_) => auth_ext_reply::handle(state, message),
    }
}

pub(super) fn show_setup_error(state: &mut AppState, error: String) {
    if let Some(flow) = state.find_onboarding_mut() {
        flow.error = Some(error);
    }
}
