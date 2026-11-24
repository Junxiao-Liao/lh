//! Coexisting delegation backends: built-in `lh` and every complete
//! `subagents.external.<name>` entry remain usable concurrently. Configuration
//! selects a default backend (`subagents.backend`, optionally overridden for
//! workflows by `workflows.backend`), and naming a missing or incomplete
//! external entry fails closed with an actionable `/config` error.

use rust_i18n::t;

use crate::configuration::{Configuration, ConfigurationKey};

use super::{
    catalog::{AgentDefinition, builtin},
    external::{
        entry::{ExternalEntry, external_entry, has_external_keys},
        keys::SubagentsBackendKey,
        strings::{
            INCOMPLETE_BACKEND, INCOMPLETE_CONFIGURED_BACKEND, INVALID_BACKEND, MISSING_BACKEND,
            MISSING_CONFIGURED_BACKEND,
        },
    },
};

pub const BUILTIN_BACKEND: &str = "lh";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackendName {
    Lh,
    External(String),
}

impl BackendName {
    pub fn parse(text: &str) -> Option<Self> {
        if text.is_empty() || text.contains('.') || text.chars().any(char::is_whitespace) {
            return None;
        }
        if text == BUILTIN_BACKEND {
            Some(Self::Lh)
        } else {
            Some(Self::External(text.to_owned()))
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Lh => BUILTIN_BACKEND,
            Self::External(name) => name.as_str(),
        }
    }

    pub fn is_lh(&self) -> bool {
        matches!(self, Self::Lh)
    }
}

impl std::fmt::Display for BackendName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DelegationBackend {
    Lh,
    External(ExternalEntry),
}

impl DelegationBackend {
    pub fn name(&self) -> &str {
        match self {
            Self::Lh => BUILTIN_BACKEND,
            Self::External(entry) => entry.name.as_str(),
        }
    }

    pub fn is_external(&self) -> bool {
        matches!(self, Self::External(_))
    }

    pub fn external_entry(&self) -> Option<&ExternalEntry> {
        match self {
            Self::Lh => None,
            Self::External(entry) => Some(entry),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackendResolutionError {
    InvalidBackend {
        value: String,
    },
    MissingExternal {
        name: String,
        config_key: Option<&'static str>,
    },
    IncompleteExternal {
        name: String,
        config_key: Option<&'static str>,
    },
}

impl std::fmt::Display for BackendResolutionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::InvalidBackend { value } => t!(INVALID_BACKEND, value = value.as_str()).to_string(),
            Self::MissingExternal {
                name,
                config_key: Some(key),
            } => t!(MISSING_CONFIGURED_BACKEND, key = *key, name = name.as_str()).to_string(),
            Self::MissingExternal {
                name,
                config_key: None,
            } => t!(MISSING_BACKEND, name = name.as_str()).to_string(),
            Self::IncompleteExternal {
                name,
                config_key: Some(key),
            } => t!(INCOMPLETE_CONFIGURED_BACKEND, key = *key, name = name.as_str()).to_string(),
            Self::IncompleteExternal {
                name,
                config_key: None,
            } => t!(INCOMPLETE_BACKEND, name = name.as_str()).to_string(),
        };
        formatter.write_str(&text)
    }
}

impl std::error::Error for BackendResolutionError {}

pub enum ResolvedTarget {
    Lh(&'static AgentDefinition),
    External(ExternalEntry),
}

pub fn default_backend_name(configuration: &Configuration) -> BackendName {
    SubagentsBackendKey::resolve(configuration)
}

pub fn resolve_named_backend(
    configuration: &Configuration,
    target: &BackendName,
    config_key: Option<&'static str>,
) -> Result<DelegationBackend, BackendResolutionError> {
    match target {
        BackendName::Lh => Ok(DelegationBackend::Lh),
        BackendName::External(name) => match external_entry(configuration, name) {
            Some(entry) => Ok(DelegationBackend::External(entry)),
            None if has_external_keys(configuration, name) => {
                Err(BackendResolutionError::IncompleteExternal {
                    name: name.clone(),
                    config_key,
                })
            }
            None => Err(BackendResolutionError::MissingExternal {
                name: name.clone(),
                config_key,
            }),
        },
    }
}

pub fn resolve_backend(
    configuration: &Configuration,
) -> Result<DelegationBackend, BackendResolutionError> {
    let name = default_backend_name(configuration);
    resolve_named_backend(configuration, &name, Some(SubagentsBackendKey::NAME))
}

/// Resolves a backend + agent pair under strict separation: under `lh`,
/// `agent` selects a built-in role (`default_lh_agent` when omitted); under an
/// external backend, `agent` is optional and defaults to the entry name, while
/// a mismatched agent fails closed.
pub fn resolve_target(
    configuration: &Configuration,
    backend_name: &BackendName,
    config_key: Option<&'static str>,
    requested_agent: Option<&str>,
    default_lh_agent: Option<&str>,
) -> Result<ResolvedTarget, String> {
    let backend = resolve_named_backend(configuration, backend_name, config_key)
        .map_err(|error| error.to_string())?;
    match backend {
        DelegationBackend::Lh => {
            let Some(agent_name) = requested_agent.or(default_lh_agent) else {
                return Err(
                    "agent is required under the lh backend (choose explore or general)".to_owned(),
                );
            };
            if let Some(agent) = builtin(agent_name) {
                return Ok(ResolvedTarget::Lh(agent));
            }
            if external_entry(configuration, agent_name).is_some() {
                return Err(format!(
                    "unknown lh agent {agent_name}; {agent_name} is a configured external backend — pass backend \"{agent_name}\""
                ));
            }
            Err(format!("unknown agent {agent_name}"))
        }
        DelegationBackend::External(entry) => {
            if let Some(agent_name) = requested_agent
                && agent_name != entry.name
            {
                return Err(format!(
                    "external backend {} has no agent {}; omit agent or pass agent \"{}\"",
                    entry.name, agent_name, entry.name
                ));
            }
            Ok(ResolvedTarget::External(entry))
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn an_unconfigured_install_resolves_the_builtin_backend() {
        assert_eq!(
            resolve_backend(&Configuration::default()).unwrap(),
            DelegationBackend::Lh
        );
    }

    #[test]
    fn backend_names_reject_dots_whitespace_and_empty() {
        assert_eq!(BackendName::parse("lh"), Some(BackendName::Lh));
        assert_eq!(
            BackendName::parse("codex-acp"),
            Some(BackendName::External("codex-acp".to_owned()))
        );
        assert!(BackendName::parse("").is_none());
        assert!(BackendName::parse("codex.v2").is_none());
        assert!(BackendName::parse("my agent").is_none());
    }

    #[test]
    fn missing_external_backend_fails_closed() {
        let error = resolve_named_backend(
            &Configuration::default(),
            &BackendName::External("codex".to_owned()),
            Some(SubagentsBackendKey::NAME),
        )
        .unwrap_err();
        assert!(matches!(
            error,
            BackendResolutionError::MissingExternal {
                name,
                config_key: Some("subagents.backend"),
            } if name == "codex"
        ));
    }
}
