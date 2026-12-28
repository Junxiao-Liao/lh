use super::{CatalogStore, ModelEntry, credentials::api_key_env_var};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderDeclaration {
    pub id: String,
    pub display_name: Option<String>,
    pub base_url: String,
    pub format: String,
    pub catalog_url: Option<String>,
    pub catalog_reader: Option<String>,
    pub models: Vec<ModelEntry>,
    pub model_facts: Vec<ModelEntry>,
    pub format_rules: Vec<FormatRule>,
    pub auth: AuthEntry,
    pub extra_headers: Vec<(String, String)>,
    pub key_page: Option<String>,
    pub key_check_url: Option<String>,
    pub expects_reasoning_text: bool,
}

impl ProviderDeclaration {
    pub(super) fn complete(&self, fetched: Vec<ModelEntry>) -> Vec<ModelEntry> {
        fetched
            .into_iter()
            .map(|entry| self.completed(entry))
            .collect()
    }

    fn completed(&self, entry: ModelEntry) -> ModelEntry {
        let facts = self.model_facts.iter().find(|model| model.id == entry.id);
        match facts {
            Some(facts) => entry.completed_by(facts.clone()),
            None => entry,
        }
    }

    pub(super) async fn find_model(
        &self,
        catalog: &CatalogStore,
        model_id: &str,
    ) -> Option<ModelEntry> {
        let fetched = catalog.read(&self.id).await.ok().flatten();
        let entries = fetched.map_or_default(|catalog| catalog.entries);
        self.find_model_among(&entries, model_id)
    }

    pub(super) fn find_model_among(
        &self,
        fetched: &[ModelEntry],
        model_id: &str,
    ) -> Option<ModelEntry> {
        fetched
            .iter()
            .chain(&self.models)
            .chain(&self.model_facts)
            .filter(|entry| entry.id == model_id)
            .cloned()
            .reduce(ModelEntry::completed_by)
    }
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
