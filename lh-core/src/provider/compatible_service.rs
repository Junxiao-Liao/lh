use serde::Deserialize;

use super::{AuthEntry, ModelEntry, ProviderDeclaration};

pub const FORMATS_OF_COMPATIBLE_SERVICES: &[&str] =
    &["responses", "chat-completions", "messages", "gemini"];

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompatibleService {
    pub id: String,
    pub name: Option<String>,
    pub base_url: String,
    pub format: String,
    pub variable: Option<String>,
    #[serde(default)]
    pub models: Vec<String>,
}

impl CompatibleService {
    pub fn model_list_url(&self) -> Option<String> {
        self.models.is_empty().then(|| {
            let whole_list = match self.format.as_str() {
                "messages" => "?limit=1000",
                "gemini" => "?pageSize=1000",
                _ => "",
            };
            format!("{}/models{whole_list}", self.base_url)
        })
    }

    pub fn model_list_reader(&self) -> &'static str {
        match self.format.as_str() {
            "gemini" => "gemini-list",
            _ => "openai-list",
        }
    }

    pub fn extra_headers(&self) -> Vec<(String, String)> {
        match self.format.as_str() {
            "messages" => vec![("anthropic-version".to_owned(), "2023-06-01".to_owned())],
            _ => Vec::new(),
        }
    }

    pub fn declaration(&self) -> ProviderDeclaration {
        let catalog_url = self.model_list_url();
        ProviderDeclaration {
            id: self.id.clone(),
            display_name: self.name.clone(),
            base_url: self.base_url.clone(),
            format: self.format.clone(),
            catalog_reader: catalog_url
                .is_some()
                .then(|| self.model_list_reader().to_owned()),
            catalog_url,
            models: self.models.iter().cloned().map(ModelEntry::named).collect(),
            model_facts: Vec::new(),
            format_rules: Vec::new(),
            auth: match &self.variable {
                Some(variable) => AuthEntry::ApiKey {
                    header: None,
                    prefix: None,
                    env_var: Some(variable.clone()),
                },
                None => AuthEntry::None,
            },
            extra_headers: self.extra_headers(),
            key_page: None,
            key_check_url: None,
            expects_reasoning_text: false,
        }
    }
}
