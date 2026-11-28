use lh_core::ConfigKeyDecl;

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
}

#[derive(Clone, Debug)]
pub struct ExtensionToolInfo {
    pub name: String,
    pub description: String,
    pub role: lh_core::ToolRole,
}

#[derive(Clone)]
pub struct ConfigSnapshot {
    pub keys: Vec<super::surface::KeyRow>,
    pub grants: Vec<super::grants::GrantEntry>,
    pub sandbox_range: Option<Vec<String>>,
    pub extensions: Vec<ExtensionSummary>,
    pub workflows: Vec<lh_core::WorkflowFile>,
    pub external_agents: Vec<String>,
    pub search_tools: Vec<String>,
    pub fetch_tools: Vec<String>,
    pub model_levels: std::collections::HashMap<String, Vec<String>>,
}
