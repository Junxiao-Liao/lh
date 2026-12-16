use lh_core::{ConfigKeyDecl, LoadedExtension};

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
}

impl ExtensionSummary {
    pub fn from_loaded(ext: &LoadedExtension) -> Self {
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
    pub workflows: Vec<lh_core::WorkflowFile>,
    pub search_tools: Vec<String>,
    pub fetch_tools: Vec<String>,
    pub model_levels: std::collections::HashMap<String, Vec<String>>,
}
