use super::catalog::{AgentDefinition, builtin};

pub const BUILTIN_BACKEND: &str = "lh";

pub fn resolve_agent(
    requested_agent: Option<&str>,
    default_agent: Option<&str>,
) -> Result<&'static AgentDefinition, String> {
    let Some(agent_name) = requested_agent.or(default_agent) else {
        return Err("agent is required (choose explore or general)".to_owned());
    };
    builtin(agent_name).ok_or_else(|| format!("unknown agent {agent_name}"))
}
