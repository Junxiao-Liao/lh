use std::path::{Path, PathBuf};

use crate::{composer::Editor, selection::Selection};

pub const WIRE_FORMATS: &[(&str, &str)] = &[
    (
        "chat-completions",
        "OpenAI Chat Completions (/chat/completions) - DeepSeek, Groq, Ollama, vLLM, OpenRouter",
    ),
    (
        "responses",
        "OpenAI Responses API (/responses) - OpenAI & compatible gateways",
    ),
    (
        "messages",
        "Anthropic Messages API (/messages) - Claude & compatible proxies",
    ),
    (
        "gemini",
        "Google Gemini API (/models/<id>:generateContent)",
    ),
];

pub const AUTH_KINDS: &[(&str, &str)] = &[
    ("api-key", "API key (stored in lh credentials or env var)"),
    ("none", "No authentication (local servers like Ollama or vLLM)"),
];

#[derive(Clone, Debug)]
pub struct CustomProviderSpec {
    pub id: String,
    pub format: String,
    pub base_url: String,
    pub auth_kind: String,
    pub env_var: Option<String>,
    pub catalog_url: Option<String>,
    pub static_models: Vec<String>,
    pub api_key: Option<String>,
}

#[derive(Clone, Debug)]
pub struct CustomProviderPlan {
    pub id: String,
    pub directory: PathBuf,
    pub manifest_toml: String,
    pub entry_lua: String,
    pub api_key: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomProviderStep {
    Id,
    Format,
    BaseUrl,
    AuthKind,
    CatalogOrModels,
    ApiKey,
}

#[derive(Clone, Debug)]
pub struct CustomProviderForm {
    pub step: CustomProviderStep,
    pub id: Editor,
    pub format_selection: Selection,
    pub base_url: Editor,
    pub auth_selection: Selection,
    pub catalog_or_models: Editor,
    pub api_key: Editor,
    pub error: Option<String>,
}

impl Default for CustomProviderForm {
    fn default() -> Self {
        Self::new()
    }
}

impl CustomProviderForm {
    pub fn new() -> Self {
        let format_labels = WIRE_FORMATS
            .iter()
            .map(|(id, desc)| format!("{id} - {desc}"))
            .collect();
        let auth_labels = AUTH_KINDS
            .iter()
            .map(|(id, desc)| format!("{id} - {desc}"))
            .collect();
        Self {
            step: CustomProviderStep::Id,
            id: Editor::new(),
            format_selection: Selection::new(format_labels),
            base_url: Editor::new(),
            auth_selection: Selection::new(auth_labels),
            catalog_or_models: Editor::new(),
            api_key: Editor::new(),
            error: None,
        }
    }

    pub fn active_editor(&self) -> Option<&Editor> {
        match self.step {
            CustomProviderStep::Id => Some(&self.id),
            CustomProviderStep::BaseUrl => Some(&self.base_url),
            CustomProviderStep::CatalogOrModels => Some(&self.catalog_or_models),
            CustomProviderStep::ApiKey => Some(&self.api_key),
            CustomProviderStep::Format | CustomProviderStep::AuthKind => None,
        }
    }

    pub fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        match self.step {
            CustomProviderStep::Id => Some(&mut self.id),
            CustomProviderStep::BaseUrl => Some(&mut self.base_url),
            CustomProviderStep::CatalogOrModels => Some(&mut self.catalog_or_models),
            CustomProviderStep::ApiKey => Some(&mut self.api_key),
            CustomProviderStep::Format | CustomProviderStep::AuthKind => None,
        }
    }

    pub fn move_up(&mut self) {
        match self.step {
            CustomProviderStep::Format => self.format_selection.move_up(),
            CustomProviderStep::AuthKind => self.auth_selection.move_up(),
            _ => {}
        }
    }

    pub fn move_down(&mut self) {
        match self.step {
            CustomProviderStep::Format => self.format_selection.move_down(),
            CustomProviderStep::AuthKind => self.auth_selection.move_down(),
            _ => {}
        }
    }

    pub fn input(&mut self, text: &str) {
        let cleaned = text.replace(['\r', '\n'], "");
        if let Some(editor) = self.active_editor_mut() {
            editor.insert(&cleaned);
        }
    }

    pub fn backspace(&mut self) {
        if let Some(editor) = self.active_editor_mut() {
            editor.backspace();
        }
    }

    pub fn selected_format(&self) -> &'static str {
        self.format_selection
            .selected_index()
            .and_then(|idx| WIRE_FORMATS.get(idx))
            .map(|(id, _)| *id)
            .unwrap_or("chat-completions")
    }

    pub fn selected_auth(&self) -> &'static str {
        self.auth_selection
            .selected_index()
            .and_then(|idx| AUTH_KINDS.get(idx))
            .map(|(id, _)| *id)
            .unwrap_or("api-key")
    }

    pub fn step_back(&mut self) -> bool {
        self.error = None;
        match self.step {
            CustomProviderStep::Id => true,
            CustomProviderStep::Format => {
                self.step = CustomProviderStep::Id;
                false
            }
            CustomProviderStep::BaseUrl => {
                self.step = CustomProviderStep::Format;
                false
            }
            CustomProviderStep::AuthKind => {
                self.step = CustomProviderStep::BaseUrl;
                false
            }
            CustomProviderStep::CatalogOrModels => {
                self.step = CustomProviderStep::AuthKind;
                false
            }
            CustomProviderStep::ApiKey => {
                self.step = CustomProviderStep::CatalogOrModels;
                false
            }
        }
    }

    pub fn advance(&mut self) -> Option<CustomProviderSpec> {
        self.error = None;
        match self.step {
            CustomProviderStep::Id => {
                let id = self.id.text().trim().to_ascii_lowercase();
                if let Err(detail) = validate_provider_id(&id) {
                    self.error = Some(detail);
                    return None;
                }
                self.id.set_text(&id);
                self.step = CustomProviderStep::Format;
                None
            }
            CustomProviderStep::Format => {
                self.step = CustomProviderStep::BaseUrl;
                None
            }
            CustomProviderStep::BaseUrl => {
                let url = self.base_url.text().trim().to_owned();
                if !url.starts_with("http://") && !url.starts_with("https://") {
                    self.error = Some("Base URL must start with http:// or https://".to_owned());
                    return None;
                }
                self.base_url.set_text(url.trim_end_matches('/'));
                self.step = CustomProviderStep::AuthKind;
                None
            }
            CustomProviderStep::AuthKind => {
                if self.catalog_or_models.is_empty() && self.selected_format() != "gemini" {
                    let base = self.base_url.text();
                    self.catalog_or_models.set_text(&format!("{base}/models"));
                }
                self.step = CustomProviderStep::CatalogOrModels;
                None
            }
            CustomProviderStep::CatalogOrModels => {
                if self.selected_auth() == "none" {
                    return Some(self.build_spec(None));
                }
                self.step = CustomProviderStep::ApiKey;
                None
            }
            CustomProviderStep::ApiKey => {
                let raw_key = self.api_key.text().trim().to_owned();
                let api_key = (!raw_key.is_empty()).then_some(raw_key);
                Some(self.build_spec(api_key))
            }
        }
    }

    fn build_spec(&self, api_key: Option<String>) -> CustomProviderSpec {
        let id = self.id.text().trim().to_ascii_lowercase();
        let format = self.selected_format().to_owned();
        let base_url = self.base_url.text().trim().trim_end_matches('/').to_owned();
        let auth_kind = self.selected_auth().to_owned();
        let env_var = if auth_kind == "api-key" {
            Some(default_env_var(&id))
        } else {
            None
        };
        let raw_models = self.catalog_or_models.text().trim().to_owned();
        let (catalog_url, static_models) = if raw_models.is_empty() {
            (Some(format!("{base_url}/models")), Vec::new())
        } else if raw_models.starts_with("http://") || raw_models.starts_with("https://") {
            (Some(raw_models), Vec::new())
        } else {
            let models = raw_models
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
                .collect();
            (None, models)
        };
        CustomProviderSpec {
            id,
            format,
            base_url,
            auth_kind,
            env_var,
            catalog_url,
            static_models,
            api_key,
        }
    }
}

pub fn validate_provider_id(id: &str) -> Result<(), String> {
    if id.is_empty() {
        return Err("Provider ID cannot be empty (example: deepseek, ollama, my-proxy)".to_owned());
    }
    let valid = id
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'));
    if !valid || !id.as_bytes()[0].is_ascii_alphanumeric() {
        return Err(
            "Provider ID must start with a letter or digit and use only a-z, 0-9, '-' or '_'"
                .to_owned(),
        );
    }
    Ok(())
}

pub fn default_env_var(id: &str) -> String {
    let upper: String = id
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    format!("{upper}_API_KEY")
}

pub fn plan_custom_provider(home: &Path, spec: &CustomProviderSpec) -> Result<CustomProviderPlan, String> {
    validate_provider_id(&spec.id)?;
    let directory = lh_core::user_data_directory(home)
        .join("extensions")
        .join(&spec.id);
    let mut toml = String::new();
    toml.push_str(&format!("name = \"{}\"\n", escape_toml(&spec.id)));
    toml.push_str("version = \"0.1.0\"\n");
    toml.push_str(&format!(
        "description = \"Custom {} provider created via /connect\"\n",
        escape_toml(&spec.format)
    ));
    toml.push_str("entry = \"main.lua\"\n");
    toml.push_str("primitives = []\n");
    toml.push_str("kinds = []\n\n");
    toml.push_str("[provider]\n");
    toml.push_str(&format!("id = \"{}\"\n", escape_toml(&spec.id)));
    toml.push_str(&format!("base_url = \"{}\"\n", escape_toml(&spec.base_url)));
    toml.push_str(&format!("format = \"{}\"\n", escape_toml(&spec.format)));
    if let Some(catalog_url) = &spec.catalog_url {
        toml.push_str(&format!("catalog_url = \"{}\"\n", escape_toml(catalog_url)));
        if spec.format == "gemini" {
            toml.push_str("catalog_reader = \"gemini-list\"\n");
        } else {
            toml.push_str("catalog_reader = \"openai-list\"\n");
        }
    }
    toml.push_str("\n[provider.auth]\n");
    toml.push_str(&format!("kind = \"{}\"\n", escape_toml(&spec.auth_kind)));
    if let Some(env_var) = &spec.env_var {
        toml.push_str(&format!("env_var = \"{}\"\n", escape_toml(env_var)));
    }
    if spec.format == "messages" {
        toml.push_str("\n[provider.extra_headers]\n");
        toml.push_str("anthropic-version = \"2023-06-01\"\n");
    }
    for model_id in &spec.static_models {
        toml.push_str("\n[[provider.models]]\n");
        toml.push_str(&format!("id = \"{}\"\n", escape_toml(model_id)));
    }
    Ok(CustomProviderPlan {
        id: spec.id.clone(),
        directory,
        manifest_toml: toml,
        entry_lua: "return {}\n".to_owned(),
        api_key: spec.api_key.clone(),
    })
}

fn escape_toml(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}
