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
