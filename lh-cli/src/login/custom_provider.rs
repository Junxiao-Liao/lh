use std::{
    net::IpAddr,
    path::{Path, PathBuf},
};

use lh_core::api::models::CompatibleService;

pub(super) const WIRE_FORMATS: &[(&str, &str)] = &[
    ("responses", super::strings::WIRE_FORMAT_RESPONSES),
    (
        "chat-completions",
        super::strings::WIRE_FORMAT_CHAT_COMPLETIONS,
    ),
    ("messages", super::strings::WIRE_FORMAT_MESSAGES),
    ("gemini", super::strings::WIRE_FORMAT_GEMINI),
];

pub(super) const AUTH_KINDS: &[(&str, &str)] = &[
    ("api-key", super::strings::AUTH_KIND_API_KEY),
    ("none", super::strings::AUTH_KIND_NONE),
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
    pub description: String,
}

#[derive(Clone, Debug)]
pub struct CustomProviderPlan {
    pub id: String,
    pub directory: PathBuf,
    pub manifest_toml: String,
    pub entry_lua: String,
    pub api_key: Option<String>,
}

#[derive(Clone, Debug)]
pub struct CustomProviderForm {
    pub dialog: crate::ui::FormDialog,
}

impl Default for CustomProviderForm {
    fn default() -> Self {
        Self::new()
    }
}

impl CustomProviderForm {
    pub fn new() -> Self {
        let format_options = WIRE_FORMATS
            .iter()
            .map(|(value, key)| ((*value).to_owned(), rust_i18n::t!(*key).to_string()))
            .collect::<Vec<_>>();
        let auth_options = AUTH_KINDS
            .iter()
            .map(|(value, key)| ((*value).to_owned(), rust_i18n::t!(*key).to_string()))
            .collect::<Vec<_>>();
        let fields = vec![
            crate::ui::FormFieldSpec::text(
                "id",
                &rust_i18n::t!(super::strings::CUSTOM_STEP_ID),
                true,
            )
            .with_placeholder(&rust_i18n::t!(super::strings::CUSTOM_ID_PLACEHOLDER)),
            crate::ui::FormFieldSpec::choice_with_labels(
                "format",
                &rust_i18n::t!(super::strings::CUSTOM_STEP_FORMAT),
                &format_options,
            )
            .with_default("responses"),
            crate::ui::FormFieldSpec::text(
                "base_url",
                &rust_i18n::t!(super::strings::CUSTOM_STEP_BASE_URL),
                true,
            )
            .with_placeholder(&rust_i18n::t!(super::strings::CUSTOM_BASE_URL_PLACEHOLDER)),
            crate::ui::FormFieldSpec::choice_with_labels(
                "auth",
                &rust_i18n::t!(super::strings::CUSTOM_STEP_AUTH),
                &auth_options,
            )
            .with_default("api-key"),
            crate::ui::FormFieldSpec::text(
                "catalog_or_models",
                &rust_i18n::t!(super::strings::CUSTOM_STEP_MODELS),
                false,
            )
            .with_placeholder(&rust_i18n::t!(super::strings::CUSTOM_MODELS_PLACEHOLDER))
            .with_help(&rust_i18n::t!(super::strings::CUSTOM_MODELS_HELP)),
            crate::ui::FormFieldSpec::masked_text(
                "api_key",
                &rust_i18n::t!(super::strings::CUSTOM_STEP_API_KEY),
                false,
            )
            .with_placeholder(&rust_i18n::t!(
                super::strings::CUSTOM_API_KEY_FORM_PLACEHOLDER
            ))
            .with_help(&rust_i18n::t!(super::strings::CUSTOM_API_KEY_HELP)),
            crate::ui::FormFieldSpec::text(
                "description",
                &rust_i18n::t!(super::strings::CUSTOM_STEP_DESCRIPTION),
                false,
            )
            .with_default(&rust_i18n::t!(super::strings::CUSTOM_DEFAULT_DESCRIPTION)),
        ];
        let spec = crate::ui::FormSpec::new(
            &rust_i18n::t!(super::strings::CUSTOM_FORM_TITLE),
            &rust_i18n::t!(super::strings::CUSTOM_FORM_SUBMIT),
            fields,
        )
        .with_validator(validate_custom_provider_values);
        Self {
            dialog: crate::ui::FormDialog::new(spec),
        }
    }

    pub fn spec_from_values(values: &crate::ui::FormValues) -> CustomProviderSpec {
        let id = provider_id_of(values.text("id").unwrap_or_default());
        let format = values.choice("format").unwrap_or("responses").to_owned();
        let base_url = with_scheme(values.text("base_url").unwrap_or_default())
            .trim_end_matches('/')
            .to_owned();
        let auth_kind = values.choice("auth").unwrap_or("api-key").to_owned();
        let env_var = (auth_kind == "api-key").then(|| default_env_var(&id));
        let raw_models = values.text("catalog_or_models").unwrap_or_default().trim();
        let (catalog_url, static_models) = if raw_models.is_empty() {
            let service = service_at(&format, &base_url);
            (service.model_list_url(), Vec::new())
        } else if raw_models.starts_with("http://") || raw_models.starts_with("https://") {
            (Some(raw_models.to_owned()), Vec::new())
        } else {
            let models = raw_models
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
                .collect();
            (None, models)
        };
        let raw_key = values.text("api_key").unwrap_or_default().trim();
        let api_key = (!raw_key.is_empty()).then(|| raw_key.to_owned());
        let description = values
            .text("description")
            .unwrap_or_default()
            .trim()
            .to_owned();
        CustomProviderSpec {
            id,
            format,
            base_url,
            auth_kind,
            env_var,
            catalog_url,
            static_models,
            api_key,
            description,
        }
    }
}

fn validate_custom_provider_values(
    values: &crate::ui::FormValues,
) -> Vec<crate::ui::FormFieldError> {
    let mut errors = Vec::new();
    let id = provider_id_of(values.text("id").unwrap_or_default());
    if let Err(message) = validate_provider_id(&id) {
        errors.push(crate::ui::FormFieldError {
            field_id: "id".to_owned(),
            message,
        });
    }
    let base_url = with_scheme(values.text("base_url").unwrap_or_default());
    if !base_url.starts_with("http://") && !base_url.starts_with("https://") {
        errors.push(crate::ui::FormFieldError {
            field_id: "base_url".to_owned(),
            message: rust_i18n::t!(super::strings::ERROR_BASE_URL).to_string(),
        });
    }
    errors
}

pub(super) fn provider_id_of(typed: &str) -> String {
    typed
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|character| match character {
            'a'..='z' | '0'..='9' | '-' | '_' => character,
            _ => '-',
        })
        .collect::<String>()
        .trim_matches(['-', '_'])
        .to_owned()
}

fn with_scheme(typed: &str) -> String {
    let address = typed.trim();
    if address.is_empty() || address.contains("://") {
        return address.to_owned();
    }
    let scheme = if is_nearby(address) { "http" } else { "https" };
    format!("{scheme}://{address}")
}

fn is_nearby(address: &str) -> bool {
    let authority = address.split('/').next().unwrap_or_default();
    let host = authority
        .rsplit_once(':')
        .filter(|(_, port)| port.bytes().all(|byte| byte.is_ascii_digit()))
        .map_or(authority, |(host, _)| host);
    match host.trim_matches(['[', ']']).parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_unspecified(),
        Ok(IpAddr::V6(ip)) => ip.is_loopback() || ip.is_unique_local(),
        Err(_) => !host.contains('.') || host.ends_with(".local"),
    }
}

pub(super) fn validate_provider_id(id: &str) -> Result<(), String> {
    if id.is_empty() {
        return Err(rust_i18n::t!(super::strings::ERROR_PROVIDER_ID_EMPTY).to_string());
    }
    Ok(())
}

pub(super) fn default_env_var(id: &str) -> String {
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

pub fn plan_custom_provider(
    home: &Path,
    spec: &CustomProviderSpec,
) -> Result<CustomProviderPlan, String> {
    validate_provider_id(&spec.id)?;
    let directory = lh_core::api::project_state::user_extensions_directory(home).join(&spec.id);
    let service = service_at(&spec.format, &spec.base_url);
    let mut toml = String::new();
    toml.push_str(&format!("name = \"{}\"\n", escape_toml(&spec.id)));
    toml.push_str("version = \"0.1.0\"\n");
    toml.push_str(&format!(
        "description = \"{}\"\n",
        escape_toml(&spec.description)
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
        toml.push_str(&format!(
            "catalog_reader = \"{}\"\n",
            service.model_list_reader()
        ));
    }
    toml.push_str("\n[provider.auth]\n");
    toml.push_str(&format!("kind = \"{}\"\n", escape_toml(&spec.auth_kind)));
    if let Some(env_var) = &spec.env_var {
        toml.push_str(&format!("env_var = \"{}\"\n", escape_toml(env_var)));
    }
    let extra_headers = service.extra_headers();
    if !extra_headers.is_empty() {
        toml.push_str("\n[provider.extra_headers]\n");
    }
    for (name, value) in extra_headers {
        toml.push_str(&format!("{name} = \"{}\"\n", escape_toml(&value)));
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

fn service_at(format: &str, base_url: &str) -> CompatibleService {
    CompatibleService {
        id: String::new(),
        name: None,
        base_url: base_url.to_owned(),
        format: format.to_owned(),
        variable: None,
        models: Vec::new(),
    }
}

fn escape_toml(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}
