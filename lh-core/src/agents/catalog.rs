//! The built-in agent catalog: code-owned definitions, no agent-definition
//! files. Only this metadata enters the parent context; the agent prompt
//! loads only in the child. A disabled agent stays listed so the caller can
//! ask the user to enable it through `/config`.

use crate::{configuration::Configuration, session_events::ChildAccess};

use super::spawn_resolution::{configured_model, enabled};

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

/// The parent-facing catalog view: metadata with effective model and state,
/// resolved from configuration. No prompt text crosses here. An external
/// entry shows its harness command instead of an lh model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogEntry {
    pub name: String,
    pub description: String,
    pub access: ChildAccess,
    pub model: Option<String>,
    pub harness: Option<String>,
    pub enabled: bool,
}

pub fn catalog_entries(configuration: &Configuration) -> Vec<CatalogEntry> {
    match crate::agents::resolve_backend(configuration) {
        crate::agents::DelegationBackend::Lh => CATALOG
            .iter()
            .map(|agent| CatalogEntry {
                name: agent.name.to_owned(),
                description: agent.description.to_owned(),
                access: agent.access,
                model: configured_model(configuration, agent.name)
                    .map(|reference| reference.as_str().to_owned()),
                harness: None,
                enabled: enabled(configuration, agent.name),
            })
            .collect(),
        crate::agents::DelegationBackend::External(entries) => entries
            .iter()
            .map(|entry| CatalogEntry {
                name: entry.name.clone(),
                description: entry.description.clone(),
                access: ChildAccess::Write,
                model: None,
                harness: Some(entry.command.clone()),
                enabled: true,
            })
            .collect(),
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