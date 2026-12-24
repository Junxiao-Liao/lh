use rust_i18n::t;
use tokio_util::sync::CancellationToken;

use crate::{
    configuration::Configuration,
    entry_tree::EntryOrdinal,
    provider::{CatalogStore, ModelReference, ProviderSet},
    store::TimestampMs,
    tools::{Action, Approver, Decision, SubagentSpawnAction, SubagentWriteAction},
};

use super::{
    catalog::AgentDefinition,
    policy::POLICY_REVISION,
    spawn_resolution::{ResolvedModel, enabled, resolve_model},
    strings::{MODEL_UNAVAILABLE, SPAWN_DISABLED, SPAWN_UNCONFIGURED},
};

#[derive(Debug)]
pub(crate) enum SpawnFailure {
    Disabled { agent: String },
    Unconfigured { agent: String },
    ModelUnavailable { model: String },
    Denied { reason: String },
    Interrupted,
}

impl std::fmt::Display for SpawnFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::Disabled { agent } => t!(SPAWN_DISABLED, agent = agent.as_str()).to_string(),
            Self::Unconfigured { agent } => {
                t!(SPAWN_UNCONFIGURED, agent = agent.as_str()).to_string()
            }
            Self::ModelUnavailable { model } => {
                t!(MODEL_UNAVAILABLE, model = model.as_str()).to_string()
            }
            Self::Denied { reason } => reason.clone(),
            Self::Interrupted => "interrupted".to_owned(),
        };
        formatter.write_str(&text)
    }
}

pub(crate) struct SpawnApprover<'a> {
    pub approver: Approver<'a>,
    pub cancel: CancellationToken,
    pub call_entry: EntryOrdinal,
    pub now: TimestampMs,
}

pub(crate) struct SpawnApprovalRequest<'a> {
    pub configuration: &'a Configuration,
    pub agent: &'a AgentDefinition,
    pub task_label: &'a str,
    pub providers: &'a ProviderSet,
    pub catalog: &'a CatalogStore,
}

impl SpawnApprover<'_> {
    pub(crate) async fn authorize(
        &self,
        request: &SpawnApprovalRequest<'_>,
        requested: Option<&ModelReference>,
    ) -> Result<ModelReference, SpawnFailure> {
        let resolved = resolve_model(request.configuration, request.agent.name, requested);
        self.authorize_resolved(request, resolved).await
    }

    pub(crate) async fn authorize_resolved(
        &self,
        request: &SpawnApprovalRequest<'_>,
        resolved: ResolvedModel,
    ) -> Result<ModelReference, SpawnFailure> {
        let SpawnApprovalRequest {
            configuration,
            agent,
            task_label,
            providers,
            catalog,
        } = *request;
        if !enabled(configuration, agent.name) {
            return Err(SpawnFailure::Disabled {
                agent: agent.name.to_owned(),
            });
        }
        let Some(model) = resolved.model else {
            return Err(SpawnFailure::Unconfigured {
                agent: agent.name.to_owned(),
            });
        };
        if !model_available(&model, providers, catalog).await {
            return Err(SpawnFailure::ModelUnavailable {
                model: model.as_str().to_owned(),
            });
        }
        if agent.access == crate::session_events::ChildAccess::Write {
            let action = Action::SubagentWrite(SubagentWriteAction {
                agent: agent.name.to_owned(),
                task_label: task_label.to_owned(),
                policy_revision: POLICY_REVISION.to_owned(),
            });
            self.authorize_action(&action).await?;
        }
        if resolved.needs_approval {
            let action = Action::SubagentSpawn(SubagentSpawnAction {
                agent: agent.name.to_owned(),
                model: model.as_str().to_owned(),
                task_label: task_label.to_owned(),
            });
            self.authorize_action(&action).await?;
        }
        Ok(model)
    }

    async fn authorize_action(&self, action: &Action) -> Result<(), SpawnFailure> {
        let decision = tokio::select! {
            biased;
            _ = self.cancel.cancelled() => return Err(SpawnFailure::Interrupted),
            decision = self.approver.authorize(action, self.call_entry, self.now, &self.cancel) => decision,
        };
        match decision {
            Decision::Allowed { .. } => Ok(()),
            Decision::Denied { reason } => Err(SpawnFailure::Denied { reason }),
        }
    }
}

async fn model_available(
    model: &ModelReference,
    providers: &ProviderSet,
    catalog: &CatalogStore,
) -> bool {
    let Ok((declaration, model_id)) = providers.resolve_model(model) else {
        return false;
    };
    if declaration.models.iter().any(|entry| entry.id == model_id) {
        return true;
    }
    match catalog.read(&declaration.id).await {
        Ok(Some(cached)) => cached.entries.iter().any(|entry| entry.id == model_id),
        _ => false,
    }
}
