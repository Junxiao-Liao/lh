use crate::{configuration::Configuration, session_events::ChildAccess};

use super::spawn_resolution::{configured_model, enabled};

pub(crate) struct AgentDefinition {
    pub name: &'static str,
    pub description: &'static str,
    pub access: ChildAccess,
    pub tools: &'static [&'static str],
}

pub(super) const EXPLORE: AgentDefinition = AgentDefinition {
    name: "explore",
    description: "Read-only codebase investigation.",
    access: ChildAccess::ReadOnly,
    tools: &["read", "bash"],
};

pub(super) const GENERAL: AgentDefinition = AgentDefinition {
    name: "general",
    description: "Write-capable implementation.",
    access: ChildAccess::Write,
    tools: &["read", "edit", "write", "bash"],
};

const CATALOG: [&AgentDefinition; 2] = [&EXPLORE, &GENERAL];

pub(crate) fn builtin(name: &str) -> Option<&'static AgentDefinition> {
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
