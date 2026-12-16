use crate::{configuration::Configuration, session_events::ChildAccess};

use super::spawn_resolution::{configured_model, enabled};

pub struct AgentDefinition {
    pub name: &'static str,
    pub description: &'static str,
    pub access: ChildAccess,
    pub tools: &'static [&'static str],
}

pub const EXPLORE: AgentDefinition = AgentDefinition {
    name: "explore",
    description: "Read-only investigation: locate code, trace behavior, survey tests and architecture. Returns findings with paths and line ranges; its intermediate searches and reads stay out of the parent context.",
    access: ChildAccess::ReadOnly,
    tools: &["read", "bash"],
};

pub const GENERAL: AgentDefinition = AgentDefinition {
    name: "general",
    description: "Write-capable delegation for implementation tasks (enabled by default; can be disabled in /config). Every command and file mutation stays an approved action; the spawn itself is approved.",
    access: ChildAccess::Write,
    tools: &["read", "edit", "write", "bash"],
};

const CATALOG: [&AgentDefinition; 2] = [&EXPLORE, &GENERAL];

pub fn builtin(name: &str) -> Option<&'static AgentDefinition> {
    CATALOG.iter().copied().find(|agent| agent.name == name)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogEntry {
    pub name: String,
    pub description: String,
    pub access: ChildAccess,
    pub model: Option<String>,
    pub enabled: bool,
}

pub fn catalog_entries(configuration: &Configuration) -> Vec<CatalogEntry> {
    CATALOG
        .iter()
        .map(|agent| CatalogEntry {
            name: agent.name.to_owned(),
            description: agent.description.to_owned(),
            access: agent.access,
            model: configured_model(configuration, agent.name)
                .map(|reference| reference.as_str().to_owned()),
            enabled: enabled(configuration, agent.name),
        })
        .collect()
}
