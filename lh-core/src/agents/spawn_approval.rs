//! The spawn approval path: General's write-spawn approval on every spawn,
//! then the model-override approval when the requested model differs from the
//! configured one. A refused, unavailable or malformed model starts nothing.

use rust_i18n::t;

use crate::{
    configuration::Configuration,
    entry_tree::EntryOrdinal,
    provider::{CatalogStore, ModelReference, ProviderSet},
    store::TimestampMs,
    tools::{
        Action, Approver, Decision, SubagentSpawnAction, SubagentWriteAction,
    },
};

use super::{
    catalog::AgentDefinition,
    external::ExternalEntry,
    policy::POLICY_REVISION,
    spawn_resolution::{ResolvedModel, enabled, resolve_model},
    strings::{MODEL_OVERRIDE_REFUSED, MODEL_UNAVAILABLE, SPAWN_DISABLED, SPAWN_UNCONFIGURED},
};

#[derive(Debug)]
pub enum SpawnFailure {
    Disabled { agent: String },
    Unconfigured { agent: String },
    ModelUnavailable { model: String },
    ModelOverrideRefused { agent: String },
    Denied { reason: String },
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
            Self::ModelOverrideRefused { agent } => {
                t!(MODEL_OVERRIDE_REFUSED, agent = agent.as_str()).to_string()
            }
            Self::Denied { reason } => reason.clone(),
        };
        formatter.write_str(&text)
    }
}

pub struct SpawnApprover<'a> {
    pub approver: Approver<'a>,
    pub call_entry: EntryOrdinal,
    pub now: TimestampMs,
}

impl SpawnApprover<'_> {
    /// Resolves and authorizes one spawn, returning the model the child runs.
    pub async fn authorize(
        &self,
        configuration: &Configuration,
        agent: &AgentDefinition,
        requested: Option<&ModelReference>,
        task_label: &str,
        providers: &ProviderSet,
        catalog: &CatalogStore,
    ) -> Result<ModelReference, SpawnFailure> {
        let resolved = resolve_model(configuration, agent.name, requested);
        self.authorize_resolved(configuration, agent, resolved, task_label, providers, catalog)
            .await
    }

    /// Authorizes a spawn whose model resolution the caller already computed,
    /// so a workflow can resolve against its own default model.
    pub async fn authorize_resolved(
        &self,
        configuration: &Configuration,
        agent: &AgentDefinition,
        resolved: ResolvedModel,
        task_label: &str,
        providers: &ProviderSet,
        catalog: &CatalogStore,
    ) -> Result<ModelReference, SpawnFailure> {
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

    /// Authorizes an external harness spawn: the same write-spawn approval
    /// as General, keyed by the entry with its definition digest as the
    /// policy revision. The harness owns its model, so a caller override is
    /// refused with an actionable message.
    pub async fn authorize_external(
        &self,
        entry: &ExternalEntry,
        requested: Option<&ModelReference>,
        task_label: &str,
    ) -> Result<(), SpawnFailure> {
        if requested.is_some() {
            return Err(SpawnFailure::ModelOverrideRefused {
                agent: entry.name.clone(),
            });
        }
        let action = Action::SubagentWrite(SubagentWriteAction {
            agent: entry.name.clone(),
            task_label: task_label.to_owned(),
            policy_revision: entry.definition_digest(),
        });
        self.authorize_action(&action).await
    }

    async fn authorize_action(&self, action: &Action) -> Result<(), SpawnFailure> {
        match self
            .approver
            .authorize(action, self.call_entry, self.now)
            .await
        {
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
    match catalog.read(&declaration.id).await {
        Ok(Some(cached)) => cached.entries.iter().any(|entry| entry.id == model_id),
        _ => false,
    }
}