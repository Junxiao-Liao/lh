use std::collections::BTreeMap;

use serde::Deserialize;

use super::schema::ManifestError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcpAgentDeclaration {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub description: Option<String>,
    pub install_hint: Option<String>,
    pub default_enabled: bool,
}

#[derive(Deserialize)]
pub(super) struct RawAcpAgent {
    name: String,
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    install_hint: Option<String>,
    #[serde(default)]
    default_enabled: bool,
}

pub(super) fn parse_acp_agent(raw: RawAcpAgent) -> Result<AcpAgentDeclaration, ManifestError> {
    let invalid = |detail: String| ManifestError::InvalidAcpAgent(detail);
    if raw.name.is_empty()
        || raw.name == "lh"
        || raw.name.contains('.')
        || raw.name.chars().any(char::is_whitespace)
    {
        return Err(invalid(
            "name must be non-empty, not \"lh\", and contain no dots or whitespace".into(),
        ));
    }
    if raw.command.trim().is_empty() {
        return Err(invalid("command must not be empty".into()));
    }
    for key in raw.env.keys() {
        if key.trim().is_empty() {
            return Err(invalid("env variable name must not be empty".into()));
        }
    }
    Ok(AcpAgentDeclaration {
        name: raw.name,
        command: raw.command,
        args: raw.args,
        env: raw.env,
        description: raw.description,
        install_hint: raw.install_hint,
        default_enabled: raw.default_enabled,
    })
}
