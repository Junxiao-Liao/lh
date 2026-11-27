use crate::{configuration::Configuration, provider::ModelReference};

use super::keys::{
    SubagentsDefaultModelKey, SubagentsGeneralEnabledKey, SubagentsModelsExploreKey,
    SubagentsModelsGeneralKey,
};

pub struct ResolvedModel {
    pub model: Option<ModelReference>,
    pub needs_approval: bool,
}

pub fn configured_model(configuration: &Configuration, agent: &str) -> Option<ModelReference> {
    let per_agent = match agent {
        "explore" => SubagentsModelsExploreKey::resolve(configuration),
        "general" => SubagentsModelsGeneralKey::resolve(configuration),
        _ => None,
    };
    per_agent.or_else(|| SubagentsDefaultModelKey::resolve(configuration))
}

pub fn resolve_model(
    configuration: &Configuration,
    agent: &str,
    requested: Option<&ModelReference>,
) -> ResolvedModel {
    resolve_with_default(
        configuration,
        agent,
        requested,
        SubagentsDefaultModelKey::resolve(configuration),
    )
}

pub fn resolve_with_default(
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

pub fn enabled(configuration: &Configuration, agent: &str) -> bool {
    match agent {
        "general" => SubagentsGeneralEnabledKey::resolve(configuration),
        _ => true,
    }
}
