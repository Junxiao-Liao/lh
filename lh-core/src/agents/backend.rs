use rust_i18n::t;

use super::{
    catalog::{AgentDefinition, builtin},
    strings::{ARG_AGENT_REQUIRED, ARG_UNKNOWN_AGENT},
};

pub(crate) const BUILTIN_BACKEND: &str = "lh";

pub(crate) fn resolve_agent(
    requested_agent: Option<&str>,
    default_agent: Option<&str>,
) -> Result<&'static AgentDefinition, String> {
    let Some(agent_name) = requested_agent.or(default_agent) else {
        return Err(t!(ARG_AGENT_REQUIRED).to_string());
    };
    builtin(agent_name).ok_or_else(|| t!(ARG_UNKNOWN_AGENT, agent = agent_name).to_string())
}
