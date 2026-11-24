//! The built-in agent catalog and coexisting backend views: code-owned
//! definitions, no agent-definition files. Only this metadata enters the
//! parent context; the agent prompt loads only in the child. A disabled agent
//! stays listed so the caller can ask the user to enable it through `/config`.

use crate::{configuration::Configuration, session_events::ChildAccess};

use super::{
    backend::{BUILTIN_BACKEND, DelegationBackend, default_backend_name, resolve_backend},
    external::entry::{ExternalEntry, external_entries},
    spawn_resolution::{configured_model, enabled},
};

pub struct AgentDefinition {
    pub name: &'static str,
    pub description: &'static str,
    pub access: ChildAccess,
    pub enabled_by_default: bool,
    /// The built-in tool allowlist. Extension tools join a child registry at
    /// assembly; the child's gate policy still constrains their effects.
    pub tools: &'static [&'static str],
}

pub const EXPLORE: AgentDefinition = AgentDefinition {
    name: "explore",
    description: "Read-only investigation: locate code, trace behavior, survey tests and architecture. Returns findings with paths and line ranges; its intermediate searches and reads stay out of the parent context.",
    access: ChildAccess::ReadOnly,
    enabled_by_default: true,
    tools: &["read", "bash"],
};

pub const GENERAL: AgentDefinition = AgentDefinition {
    name: "general",
    description: "Write-capable delegation for implementation tasks after the user enables it. Every command and file mutation stays an approved action; the spawn itself is approved.",
    access: ChildAccess::Write,
    enabled_by_default: false,
    tools: &["read", "edit", "write", "bash"],
};

const CATALOG: [&AgentDefinition; 2] = [&EXPLORE, &GENERAL];

pub fn catalog() -> &'static [&'static AgentDefinition] {
    &CATALOG
}

pub fn builtin(name: &str) -> Option<&'static AgentDefinition> {
    CATALOG.iter().copied().find(|agent| agent.name == name)
}

/// One agent entry in a delegation catalog: metadata with effective model or
/// harness command and state, resolved from configuration. No prompt text
/// crosses here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogEntry {
    pub backend: String,
    pub name: String,
    pub description: String,
    pub access: ChildAccess,
    pub model: Option<String>,
    pub harness: Option<String>,
    pub enabled: bool,
}

/// Compact metadata for a non-default configured backend in the parent
/// catalog, so the main agent knows what backends it can target in real time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtherBackendSummary {
    pub name: String,
    pub summary: String,
}

/// The parent-facing delegation catalog: full entries for the active default
/// backend (or an explicit error when the configured default is missing or
/// incomplete) plus a compact list of every other configured backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DelegationCatalog {
    pub default_backend: String,
    pub default_error: Option<String>,
    pub default_entries: Vec<CatalogEntry>,
    pub other_backends: Vec<OtherBackendSummary>,
}

fn builtin_entries(configuration: &Configuration) -> Vec<CatalogEntry> {
    CATALOG
        .iter()
        .map(|agent| CatalogEntry {
            backend: BUILTIN_BACKEND.to_owned(),
            name: agent.name.to_owned(),
            description: agent.description.to_owned(),
            access: agent.access,
            model: configured_model(configuration, agent.name)
                .map(|reference| reference.as_str().to_owned()),
            harness: None,
            enabled: enabled(configuration, agent.name),
        })
        .collect()
}

fn external_catalog_entry(entry: &ExternalEntry) -> CatalogEntry {
    CatalogEntry {
        backend: entry.name.clone(),
        name: entry.name.clone(),
        description: entry.description.clone(),
        access: ChildAccess::Write,
        model: None,
        harness: Some(entry.command.clone()),
        enabled: true,
    }
}

fn external_summary(entry: &ExternalEntry) -> OtherBackendSummary {
    let summary = if entry.description == entry.name {
        format!("harness: {}", entry.command)
    } else {
        format!("harness: {}; {}", entry.command, entry.description)
    };
    OtherBackendSummary {
        name: entry.name.clone(),
        summary,
    }
}

fn builtin_summary() -> OtherBackendSummary {
    OtherBackendSummary {
        name: BUILTIN_BACKEND.to_owned(),
        summary: "built-in subagents: explore, general".to_owned(),
    }
}

pub fn parent_catalog(configuration: &Configuration) -> DelegationCatalog {
    let default_name = default_backend_name(configuration);
    let externals = external_entries(configuration);
    match resolve_backend(configuration) {
        Ok(DelegationBackend::Lh) => DelegationCatalog {
            default_backend: BUILTIN_BACKEND.to_owned(),
            default_error: None,
            default_entries: builtin_entries(configuration),
            other_backends: externals.iter().map(external_summary).collect(),
        },
        Ok(DelegationBackend::External(active)) => {
            let mut other_backends = vec![builtin_summary()];
            other_backends.extend(
                externals
                    .iter()
                    .filter(|entry| entry.name != active.name)
                    .map(external_summary),
            );
            DelegationCatalog {
                default_backend: active.name.clone(),
                default_error: None,
                default_entries: vec![external_catalog_entry(&active)],
                other_backends,
            }
        }
        Err(error) => {
            let mut other_backends = vec![builtin_summary()];
            other_backends.extend(externals.iter().map(external_summary));
            DelegationCatalog {
                default_backend: default_name.as_str().to_owned(),
                default_error: Some(error.to_string()),
                default_entries: Vec::new(),
                other_backends,
            }
        }
    }
}

/// The default backend's entries only.
pub fn catalog_entries(configuration: &Configuration) -> Vec<CatalogEntry> {
    parent_catalog(configuration).default_entries
}

/// Every configured backend's entries with the active default backend first,
/// for `/subtask` selection across coexisting backends.
pub fn all_catalog_entries(configuration: &Configuration) -> Vec<CatalogEntry> {
    let builtins = builtin_entries(configuration);
    let externals: Vec<CatalogEntry> = external_entries(configuration)
        .iter()
        .map(external_catalog_entry)
        .collect();
    match resolve_backend(configuration) {
        Ok(DelegationBackend::External(active)) => {
            let mut entries = vec![external_catalog_entry(&active)];
            entries.extend(builtins);
            entries.extend(
                externals
                    .into_iter()
                    .filter(|entry| entry.backend != active.name),
            );
            entries
        }
        Ok(DelegationBackend::Lh) | Err(_) => {
            let mut entries = builtins;
            entries.extend(externals);
            entries
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn the_catalog_lists_both_builtins() {
        assert_eq!(catalog().len(), 2);
        assert_eq!(builtin("explore").unwrap().access, ChildAccess::ReadOnly);
        assert_eq!(builtin("general").unwrap().access, ChildAccess::Write);
        assert!(!builtin("general").unwrap().enabled_by_default);
        assert!(builtin("plan").is_none());
    }

    #[test]
    fn no_builtin_lists_a_parent_only_tool() {
        for agent in catalog() {
            for tool in agent.tools {
                assert!(!matches!(*tool, "plan" | "memory" | "ask" | "subagent" | "workflow"));
            }
        }
    }
}
