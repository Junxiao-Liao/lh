use super::ModelEntry;
use super::credentials::api_key_env_var;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderDeclaration {
    pub id: String,
    pub base_url: String,
    pub format: String,
    pub catalog_url: Option<String>,
    pub catalog_reader: Option<String>,
    pub models: Vec<ModelEntry>,
    pub format_rules: Vec<FormatRule>,
    pub auth: AuthEntry,
    pub extra_headers: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatRule {
    pub pattern: String,
    pub format: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthEntry {
    None,
    ApiKey {
        header: Option<String>,
        prefix: Option<String>,
        env_var: Option<String>,
    },
    Login {
        flow: String,
    },
}

impl AuthEntry {
    pub fn api_key() -> Self {
        Self::ApiKey {
            header: None,
            prefix: None,
            env_var: None,
        }
    }

    pub fn method_name(&self) -> &str {
        match self {
            Self::None => "none",
            Self::ApiKey { .. } => "api-key",
            Self::Login { flow } => flow,
        }
    }

    pub fn is_login(&self) -> bool {
        matches!(self, Self::Login { .. })
    }

    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    pub fn env_var_name(&self, provider_id: &str) -> Option<String> {
        match self {
            Self::ApiKey {
                env_var: Some(name),
                ..
            } => Some(name.clone()),
            Self::ApiKey { env_var: None, .. } => Some(api_key_env_var(provider_id)),
            Self::None | Self::Login { .. } => None,
        }
    }
}
