use std::collections::BTreeMap;

use lh_core::api::config::WriteScope;
use lh_core::api::extensions::{
    ConfigKeyDecl, ConfigValidationIssue, ExtensionActivationSource, LoadedExtension,
};
use lh_core::api::models::infer_thinking;

use crate::models::effort_name;

#[derive(Clone, Debug)]
pub struct ExtensionSummary {
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    pub source_label: String,
    pub default_enabled: bool,
    pub enabled: bool,
    pub enabled_scope: Option<WriteScope>,
    pub role_priority: Option<i32>,
    pub is_official: bool,
    pub is_project: bool,
    pub provider_id: Option<String>,
    pub provider_format: Option<String>,
    pub provider_base_url: Option<String>,
    pub tools: Vec<ExtensionToolInfo>,
    pub config_keys: Vec<ConfigKeyDecl>,
    pub config_values: BTreeMap<String, String>,
    pub secrets: Vec<ExtensionSecretSummary>,
    pub validation_issues: Vec<ConfigValidationIssue>,
}

impl ExtensionSummary {
    pub fn from_loaded(ext: &LoadedExtension) -> Self {
        let is_project = ext.source.is_project();
        let is_official = !is_project && crate::ext::is_official_extension(&ext.name);
        Self {
            name: ext.name.clone(),
            version: ext.version.clone(),
            description: ext.description.clone(),
            source_label: ext.source.label(),
            default_enabled: ext.default_enabled,
            enabled: ext.enabled,
            enabled_scope: ext.enabled_scope,
            role_priority: ext.role_priority,
            is_official,
            is_project,
            provider_id: ext.provider.as_ref().map(|p| p.id.clone()),
            provider_format: ext.provider.as_ref().map(|p| p.format.clone()),
            provider_base_url: ext.provider.as_ref().map(|p| p.base_url.clone()),
            tools: ext
                .scripted
                .as_ref()
                .map_or(&[][..], |scripted| scripted.tools.as_slice())
                .iter()
                .map(|tool| ExtensionToolInfo {
                    name: tool.name.clone(),
                    description: tool.description.clone(),
                    role: tool.role,
                })
                .collect(),
            config_keys: ext.config_keys.clone(),
            config_values: BTreeMap::new(),
            secrets: ext
                .secrets
                .iter()
                .map(|secret| ExtensionSecretSummary {
                    name: secret.name.clone(),
                    label: secret.label.clone(),
                    required: secret.required,
                    env_var: secret.env_var.clone().unwrap_or_else(|| {
                        lh_core::api::extensions::default_secret_env_var(&ext.name, &secret.name)
                    }),
                    description: secret.description.clone(),
                    configured: false,
                })
                .collect(),
            validation_issues: Vec::new(),
        }
    }

    pub fn activation_source(&self) -> ExtensionActivationSource {
        if self.is_project {
            ExtensionActivationSource::Project
        } else if self.is_official {
            ExtensionActivationSource::Official
        } else {
            ExtensionActivationSource::User
        }
    }

    pub fn manages_mcp_servers(&self) -> bool {
        self.name == "mcp"
    }

    pub fn needs_config(&self) -> bool {
        !self.validation_issues.is_empty()
    }
}

#[derive(Clone, Debug)]
pub struct ExtensionSecretSummary {
    pub name: String,
    pub label: Option<String>,
    pub required: bool,
    pub env_var: String,
    pub description: Option<String>,
    pub configured: bool,
}

#[derive(Clone, Debug)]
pub struct ExtensionToolInfo {
    pub name: String,
    pub description: String,
    pub role: lh_core::api::tools::ToolRole,
}

#[derive(Clone)]
pub struct ConfigSnapshot {
    pub keys: Vec<super::model::KeyRow>,
    pub model_protocols: Vec<lh_core::api::models::ModelProtocolOverride>,
    pub grants: Vec<super::grants::GrantEntry>,
    pub sandbox_range: Option<Vec<String>>,
    pub extensions: Vec<ExtensionSummary>,
    pub mcp_servers: Vec<lh_core::api::mcp::McpServerConfig>,
    pub search_tools: Vec<String>,
    pub fetch_tools: Vec<String>,
    pub model_levels: std::collections::HashMap<String, Vec<String>>,
}

impl ConfigSnapshot {
    pub fn effort_name(&self, model: &str, effort: f64) -> Option<String> {
        self.model_levels.get(model).map_or_else(
            || effort_name(effort, &infer_thinking(model, None).0),
            |levels| effort_name(effort, levels),
        )
    }
}
