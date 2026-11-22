//! Pure spawn-time model resolution: a per-agent model over the shared
//! default, never the parent session model. A requested model equal to the
//! configured one starts without a prompt; a differing or absent configured
//! model needs the spawn approval.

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

/// Resolution with an explicit shared default: workflows resolve against
/// `workflows.default_model`, never the parent session model.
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn reference(text: &str) -> ModelReference {
        ModelReference::parse(text).unwrap()
    }

    #[test]
    fn no_configuration_leaves_the_spawn_unconfigured() {
        let configuration = Configuration::default();
        let resolved = resolve_model(&configuration, "explore", None);
        assert!(resolved.model.is_none());
        assert!(!resolved.needs_approval);
    }

    #[test]
    fn a_requested_model_without_configuration_needs_approval() {
        let configuration = Configuration::default();
        let resolved = resolve_model(&configuration, "explore", Some(&reference("p/m")));
        assert_eq!(resolved.model, Some(reference("p/m")));
        assert!(resolved.needs_approval);
    }

    #[test]
    fn general_is_disabled_until_configured() {
        let configuration = Configuration::default();
        assert!(enabled(&configuration, "explore"));
        assert!(!enabled(&configuration, "general"));
    }
}