mod auth_ext_reply;
mod config_reply;
mod model_reply;
mod overlay_reply;
mod session_reply;

pub use auth_ext_reply::provider_choices;
pub(super) use config_reply::show_config_write_result;

use super::{
    composer_input::make_session_title,
    effect::Effect,
    session_event::apply_session_event,
    state::{AppState, EngineMessage},
};
use crate::transcript::Block;

pub(super) fn handle_engine(state: &mut AppState, message: EngineMessage) -> Vec<Effect> {
    match message {
        EngineMessage::Session { session, event } => apply_session_event(state, &session, event),
        EngineMessage::TurnFinished { .. }
        | EngineMessage::SubmitFailed { .. }
        | EngineMessage::SessionsLoaded(_)
        | EngineMessage::ReadOnlyLoaded { .. }
        | EngineMessage::SessionOpened(_)
        | EngineMessage::ExportFinished(_)
        | EngineMessage::TreeLoaded { .. }
        | EngineMessage::Rewound { .. }
        | EngineMessage::PlanLoaded { .. }
        | EngineMessage::PlanWritten(_)
        | EngineMessage::BtwDelta { .. }
        | EngineMessage::BtwFinished { .. }
        | EngineMessage::ContextLoaded { .. }
        | EngineMessage::TaskOutputLoaded { .. }
        | EngineMessage::CompactionRequested { .. }
        | EngineMessage::FilesLoaded { .. } => session_reply::handle(state, message),
        EngineMessage::Approval { .. }
        | EngineMessage::Question { .. }
        | EngineMessage::TrustPrompt { .. }
        | EngineMessage::AgentsLoaded { .. }
        | EngineMessage::DynamicWorkflowsLoaded { .. }
        | EngineMessage::SkillsLoaded(_)
        | EngineMessage::SkillLoaded { .. }
        | EngineMessage::SubtaskFinished { .. }
        | EngineMessage::DynamicWorkflowFinished { .. }
        | EngineMessage::DeepResearchFinished { .. } => overlay_reply::handle(state, message),
        EngineMessage::ModelsLoaded { .. }
        | EngineMessage::ConfigModelSlotLoaded { .. }
        | EngineMessage::OnboardingModelsLoaded { .. }
        | EngineMessage::ModelWindowLoaded { .. }
        | EngineMessage::ModelSet { .. } => model_reply::handle(state, message),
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

pub(super) fn first_user_title(blocks: &[Block]) -> String {
    blocks
        .iter()
        .find_map(|block| match block {
            Block::User { text } => Some(make_session_title(text)),
            _ => None,
        })
        .unwrap_or_default()
}

pub(super) fn set_onboarding_status_message(state: &mut AppState, message: String, is_error: bool) {
    if let Some(flow) = state.find_onboarding_mut() {
        flow.status_message = Some((message, is_error));
    }
}
