//! Pure workflow backend resolution: resolves a workflow child's backend in
//! order from the `agent()` call's `backend` option, an optional run-level
//! `backend` override on the `workflow` tool, `workflows.backend`, and
//! `subagents.backend`, failing closed on missing or incomplete external
//! entries.

use crate::{
    agents::{
        BackendName, BackendResolutionError, ResolvedTarget, default_backend_name,
        external::SubagentsBackendKey, resolve_target,
    },
    configuration::{Configuration, ConfigurationKey},
};

use super::keys::WorkflowsBackendKey;

pub fn resolve_child_target(
    configuration: &Configuration,
    run_backend: Option<&str>,
    call_backend: Option<&str>,
    requested_agent: Option<&str>,
) -> Result<(BackendName, ResolvedTarget), String> {
    let (backend_name, config_key) = if let Some(text) = call_backend {
        let name = BackendName::parse(text).ok_or_else(|| {
            BackendResolutionError::InvalidBackend {
                value: text.to_owned(),
            }
            .to_string()
        })?;
        (name, None)
    } else if let Some(text) = run_backend {
        let name = BackendName::parse(text).ok_or_else(|| {
            BackendResolutionError::InvalidBackend {
                value: text.to_owned(),
            }
            .to_string()
        })?;
        (name, None)
    } else if let Some(name) = WorkflowsBackendKey::resolve(configuration) {
        (name, Some(WorkflowsBackendKey::NAME))
    } else {
        (
            default_backend_name(configuration),
            Some(SubagentsBackendKey::NAME),
        )
    };
    let target = resolve_target(
        configuration,
        &backend_name,
        config_key,
        requested_agent,
        Some("explore"),
    )?;
    Ok((backend_name, target))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn an_unconfigured_workflow_defaults_to_lh_explore() {
        let (backend, target) =
            resolve_child_target(&Configuration::default(), None, None, None).unwrap();
        assert_eq!(backend, BackendName::Lh);
        assert!(matches!(target, ResolvedTarget::Lh(agent) if agent.name == "explore"));
    }

    #[test]
    fn a_missing_override_backend_fails_closed() {
        let error = resolve_child_target(
            &Configuration::default(),
            Some("missing"),
            None,
            None,
        )
        .err()
        .unwrap();
        assert!(error.contains("missing"));
    }

    #[test]
    fn call_override_outranks_run_override() {
        let (backend, target) = resolve_child_target(
            &Configuration::default(),
            Some("missing"),
            Some("lh"),
            Some("general"),
        )
        .unwrap();
        assert_eq!(backend, BackendName::Lh);
        assert!(matches!(target, ResolvedTarget::Lh(agent) if agent.name == "general"));
    }
}
