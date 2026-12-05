use lh_core::{ConfigKeyDecl, Configuration, LoadedExtension};

use super::path_probe::find_in_path;

#[derive(Clone, Debug)]
pub struct AcpAgentSummary {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub description: String,
    pub install_hint: Option<String>,
    pub enabled: bool,
    pub found_path: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ExtensionSummary {
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    pub source_label: String,
    pub directory: String,
    pub provider_id: Option<String>,
    pub provider_format: Option<String>,
    pub provider_base_url: Option<String>,
    pub tools: Vec<ExtensionToolInfo>,
    pub config_keys: Vec<ConfigKeyDecl>,
    pub secrets: Vec<ExtensionSecretSummary>,
    pub acp_agent: Option<AcpAgentSummary>,
}

impl ExtensionSummary {
    pub fn from_loaded(ext: &LoadedExtension, configuration: &Configuration) -> Self {
        let acp_agent = ext.acp_agent.as_ref().map(|decl| {
            let enabled_key = format!("subagents.external.{}.enabled", decl.name);
            let command_key = format!("subagents.external.{}.command", decl.name);
            let args_key = format!("subagents.external.{}.args", decl.name);
            let desc_key = format!("subagents.external.{}.description", decl.name);

            let enabled = configuration
                .resolved_text(&enabled_key)
                .map(|raw| {
                    matches!(
                        raw.trim().to_ascii_lowercase().as_str(),
                        "true" | "1" | "yes" | "on"
                    )
                })
                .unwrap_or(decl.default_enabled);

            let command = configuration
                .resolved_text(&command_key)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| decl.command.clone());

            let args = configuration
                .resolved_text(&args_key)
                .and_then(|raw| serde_json::from_str::<Vec<String>>(raw).ok())
                .unwrap_or_else(|| decl.args.clone());

            let description = configuration
                .resolved_text(&desc_key)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
                .or_else(|| decl.description.clone())
                .or_else(|| ext.description.clone())
                .unwrap_or_default();

            let found_path = find_in_path(&command);
            AcpAgentSummary {
                name: decl.name.clone(),
                command,
                args,
                description,
                install_hint: decl.install_hint.clone(),
                enabled,
                found_path,
            }
        });

        Self {
            name: ext.name.clone(),
            version: ext.version.clone(),
            description: ext.description.clone(),
            source_label: ext.source.label().to_owned(),
            directory: ext.directory.display().to_string(),
            provider_id: ext.provider.as_ref().map(|p| p.id.clone()),
            provider_format: ext.provider.as_ref().map(|p| p.format.clone()),
            provider_base_url: ext.provider.as_ref().map(|p| p.base_url.clone()),
            tools: ext
                .scripted
                .as_ref()
                .map(|scripted| scripted.tools.as_slice())
                .unwrap_or(&[])
                .iter()
                .map(|tool| ExtensionToolInfo {
                    name: tool.name.clone(),
                    description: tool.description.clone(),
                    role: tool.role,
                })
                .collect(),
            config_keys: ext.config_keys.clone(),
            secrets: ext
                .secrets
                .iter()
                .map(|secret| ExtensionSecretSummary {
                    name: secret.name.clone(),
                    env_var: secret
                        .env_var
                        .clone()
                        .unwrap_or_else(|| lh_core::default_secret_env_var(&ext.name, &secret.name)),
                    description: secret.description.clone(),
                    configured: false,
                })
                .collect(),
            acp_agent,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExtensionSecretSummary {
    pub name: String,
    pub env_var: String,
    pub description: Option<String>,
    pub configured: bool,
}

#[derive(Clone, Debug)]
pub struct ExtensionToolInfo {
    pub name: String,
    pub description: String,
    pub role: lh_core::ToolRole,
}

#[derive(Clone)]
pub struct ConfigSnapshot {
    pub keys: Vec<super::model::KeyRow>,
    pub model_protocols: Vec<lh_core::ModelProtocolOverride>,
    pub grants: Vec<super::grants::GrantEntry>,
    pub sandbox_range: Option<Vec<String>>,
    pub extensions: Vec<ExtensionSummary>,
    pub acp_agents: Vec<AcpAgentSummary>,
    pub workflows: Vec<lh_core::WorkflowFile>,
    pub external_agents: Vec<String>,
    pub search_tools: Vec<String>,
    pub fetch_tools: Vec<String>,
    pub model_levels: std::collections::HashMap<String, Vec<String>>,
}
