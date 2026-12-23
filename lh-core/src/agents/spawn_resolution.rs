use crate::{
    configuration::Configuration,
    provider::{
        ModelReference, ThinkingValue,
        keys::{ModelKey, ThinkingKey},
    },
};

use super::keys::{
    SubagentsDefaultEffortKey, SubagentsDefaultModelKey, SubagentsEffortsExploreKey,
    SubagentsEffortsGeneralKey, SubagentsGeneralEnabledKey, SubagentsModelsExploreKey,
    SubagentsModelsGeneralKey,
};

pub(crate) struct ResolvedModel {
    pub model: Option<ModelReference>,
    pub needs_approval: bool,
}

pub fn configured_model(configuration: &Configuration, agent: &str) -> Option<ModelReference> {
    let per_agent = match agent {
        "explore" => SubagentsModelsExploreKey::resolve(configuration),
        "general" => SubagentsModelsGeneralKey::resolve(configuration),
        _ => None,
    };
    per_agent
        .or_else(|| SubagentsDefaultModelKey::resolve(configuration))
        .or_else(|| ModelKey::resolve(configuration))
}

pub(crate) fn configured_effort_override(
    configuration: &Configuration,
    agent: &str,
) -> Option<ThinkingValue> {
    let per_agent = match agent {
        "explore" => SubagentsEffortsExploreKey::resolve(configuration),
        "general" => SubagentsEffortsGeneralKey::resolve(configuration),
        _ => None,
    };
    per_agent.or_else(|| SubagentsDefaultEffortKey::resolve(configuration))
}

pub fn configured_effort(configuration: &Configuration, agent: &str) -> ThinkingValue {
    configured_effort_override(configuration, agent)
        .unwrap_or_else(|| ThinkingKey::resolve(configuration))
}

pub(super) fn resolve_model(
    configuration: &Configuration,
    agent: &str,
    requested: Option<&ModelReference>,
) -> ResolvedModel {
    resolve_with_default(
        configuration,
        agent,
        requested,
        SubagentsDefaultModelKey::resolve(configuration)
            .or_else(|| ModelKey::resolve(configuration)),
    )
}

pub(crate) fn resolve_with_default(
    configuration: &Configuration,
    agent: &str,
    requested: Option<&ModelReference>,
    default: Option<ModelReference>,
) -> ResolvedModel {
    let per_agent = match agent {
        "explore" => SubagentsModelsExploreKey::resolve(configuration),
        "general" => SubagentsModelsGeneralKey::resolve(configuration),
        _ => None,
    };
    let configured = per_agent.or(default);
    match requested {
        Some(requested) => ResolvedModel {
            model: Some(requested.clone()),
            needs_approval: configured.as_ref() != Some(requested),
        },
        None => ResolvedModel {
            model: configured,
            needs_approval: false,
        },
    }
}

pub(super) fn enabled(configuration: &Configuration, agent: &str) -> bool {
    match agent {
        "general" => SubagentsGeneralEnabledKey::resolve(configuration),
        _ => true,
    }
}
