use std::collections::BTreeMap;

use rust_i18n::t;
use serde::Deserialize;

use crate::{
    extensions::strings::{
        MANIFEST_EMPTY_FIELD, MANIFEST_ENTRY_REQUIRED, MANIFEST_INVALID_CONFIG_KEY,
        MANIFEST_INVALID_PROVIDER, MANIFEST_INVALID_SECRET, MANIFEST_INVALID_TOML,
        MANIFEST_UNKNOWN_KIND, MANIFEST_UNKNOWN_PRIMITIVE,
    },
    provider::{AuthEntry, FormatRule, ModelEntry, ProviderDeclaration, ThinkingStyle, formats},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    pub entry: Option<String>,
    pub default_enabled: bool,
    pub role_priority: Option<i32>,
    pub primitives: Vec<Primitive>,
    pub kinds: Vec<Kind>,
    pub provider: Option<ProviderDeclaration>,
    pub config_keys: Vec<ConfigKeyDecl>,
    pub secrets: Vec<SecretDecl>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primitive {
    Exec,
    ReadFile,
    WriteFile,
    Log,
    Time,
    Fetch,
    Mcp,
}

impl Primitive {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Exec => "exec",
            Self::ReadFile => "read-file",
            Self::WriteFile => "write-file",
            Self::Log => "log",
            Self::Time => "time",
            Self::Fetch => "fetch",
            Self::Mcp => "mcp",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "exec" => Some(Self::Exec),
            "read-file" => Some(Self::ReadFile),
            "write-file" => Some(Self::WriteFile),
            "log" => Some(Self::Log),
            "time" => Some(Self::Time),
            "fetch" => Some(Self::Fetch),
            "mcp" => Some(Self::Mcp),
            _ => None,
        }
    }

    pub fn from_name(text: &str) -> Option<Self> {
        Self::parse(text)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Tool,
    Command,
    Hook,
    CatalogReader,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tool => "tool",
            Self::Command => "command",
            Self::Hook => "hook",
            Self::CatalogReader => "catalog-reader",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "tool" => Some(Self::Tool),
            "command" => Some(Self::Command),
            "hook" => Some(Self::Hook),
            "catalog-reader" => Some(Self::CatalogReader),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigKeyDecl {
    pub name: String,
    pub label: Option<String>,
    pub value_type: String,
    pub required: bool,
    pub default: Option<String>,
    pub options: Vec<String>,
    pub min: Option<i64>,
    pub max: Option<i64>,
    pub placeholder: Option<String>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretDecl {
    pub name: String,
    pub label: Option<String>,
    pub required: bool,
    pub env_var: Option<String>,
    pub hosts: Vec<String>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestError {
    InvalidToml(String),
    EmptyField(&'static str),
    EntryRequired(&'static str),
    UnknownPrimitive(String),
    UnknownKind(String),
    InvalidProvider(String),
    InvalidConfigKey(String),
    InvalidSecret(String),
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::InvalidToml(detail) => {
                t!(MANIFEST_INVALID_TOML, detail = detail.as_str()).to_string()
            }
            Self::EmptyField(field) => t!(MANIFEST_EMPTY_FIELD, field = field).to_string(),
            Self::EntryRequired(field) => t!(MANIFEST_ENTRY_REQUIRED, field = field).to_string(),
            Self::UnknownPrimitive(name) => {
                t!(MANIFEST_UNKNOWN_PRIMITIVE, name = name.as_str()).to_string()
            }
            Self::UnknownKind(name) => t!(MANIFEST_UNKNOWN_KIND, name = name.as_str()).to_string(),
            Self::InvalidProvider(detail) => {
                t!(MANIFEST_INVALID_PROVIDER, detail = detail.as_str()).to_string()
            }
            Self::InvalidConfigKey(detail) => {
                t!(MANIFEST_INVALID_CONFIG_KEY, detail = detail.as_str()).to_string()
            }
            Self::InvalidSecret(detail) => {
                t!(MANIFEST_INVALID_SECRET, detail = detail.as_str()).to_string()
            }
        };
        formatter.write_str(&text)
    }
}

impl std::error::Error for ManifestError {}

pub fn parse(text: &str) -> Result<Manifest, ManifestError> {
    let raw: RawManifest =
        toml::from_str(text).map_err(|error| ManifestError::InvalidToml(error.to_string()))?;
    if raw.name.is_empty() {
        return Err(ManifestError::EmptyField("name"));
    }
    if raw.version.is_empty() {
        return Err(ManifestError::EmptyField("version"));
    }
    if let Some(ref entry) = raw.entry
        && entry.trim().is_empty()
    {
        return Err(ManifestError::EmptyField("entry"));
    }
    let primitives = raw
        .primitives
        .iter()
        .map(|name| {
            Primitive::parse(name).ok_or_else(|| ManifestError::UnknownPrimitive(name.clone()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let kinds = raw
        .kinds
        .iter()
        .map(|name| Kind::parse(name).ok_or_else(|| ManifestError::UnknownKind(name.clone())))
        .collect::<Result<Vec<_>, _>>()?;
    let provider = raw.provider.map(parse_provider).transpose()?;
    let config_keys = raw
        .config
        .iter()
        .map(parse_config_key)
        .collect::<Result<Vec<_>, _>>()?;
    let secrets = raw
        .secrets
        .iter()
        .map(parse_secret)
        .collect::<Result<Vec<_>, _>>()?;
    if raw.entry.is_none() {
        if !kinds.is_empty() {
            return Err(ManifestError::EntryRequired("kinds"));
        }
        if !primitives.is_empty() {
            return Err(ManifestError::EntryRequired("primitives"));
        }
        if !secrets.is_empty() {
            return Err(ManifestError::EntryRequired("secrets"));
        }
    }
    Ok(Manifest {
        name: raw.name,
        version: raw.version,
        description: raw.description,
        entry: raw.entry,
        default_enabled: raw.default_enabled,
        role_priority: raw.role_priority,
        primitives,
        kinds,
        provider,
        config_keys,
        secrets,
    })
}

fn parse_provider(raw: RawProvider) -> Result<ProviderDeclaration, ManifestError> {
    let invalid = |detail: String| ManifestError::InvalidProvider(detail);
    if raw.id.is_empty() {
        return Err(invalid(
            t!(crate::extensions::strings::VALIDATION_ID_EMPTY).to_string(),
        ));
    }
    if raw.base_url.is_empty() {
        return Err(invalid(
            t!(crate::extensions::strings::VALIDATION_BASE_URL_EMPTY).to_string(),
        ));
    }
    if raw.format.is_empty() {
        return Err(invalid(
            t!(crate::extensions::strings::VALIDATION_FORMAT_EMPTY).to_string(),
        ));
    }
    if raw
        .catalog_url
        .as_deref()
        .is_some_and(|url| url.trim().is_empty())
    {
        return Err(invalid(
            t!(crate::extensions::strings::VALIDATION_CATALOG_URL_EMPTY).to_string(),
        ));
    }
    if raw
        .catalog_reader
        .as_deref()
        .is_some_and(|reader| reader.trim().is_empty())
    {
        return Err(invalid(
            t!(crate::extensions::strings::VALIDATION_CATALOG_READER_EMPTY).to_string(),
        ));
    }
    let auth = raw.auth.ok_or_else(|| {
        invalid(t!(crate::extensions::strings::VALIDATION_AUTH_REQUIRED).to_string())
    })?;
    let auth = match auth.kind.as_str() {
        "none" => AuthEntry::None,
        "api-key" => {
            if auth
                .header
                .as_deref()
                .is_some_and(|value| value.trim().is_empty())
            {
                return Err(invalid(
                    t!(crate::extensions::strings::VALIDATION_AUTH_HEADER_EMPTY).to_string(),
                ));
            }
            if auth
                .env_var
                .as_deref()
                .is_some_and(|value| value.trim().is_empty())
            {
                return Err(invalid(
                    t!(crate::extensions::strings::VALIDATION_AUTH_ENV_VAR_EMPTY).to_string(),
                ));
            }
            AuthEntry::ApiKey {
                header: auth.header,
                prefix: auth.prefix,
                env_var: auth.env_var,
            }
        }
        "login" => {
            let flow = auth.flow.filter(|flow| !flow.is_empty()).ok_or_else(|| {
                invalid(t!(crate::extensions::strings::VALIDATION_LOGIN_FLOW_EMPTY).to_string())
            })?;
            AuthEntry::Login { flow }
        }
        other => {
            return Err(invalid(
                t!(
                    crate::extensions::strings::VALIDATION_UNKNOWN_AUTH_KIND,
                    kind = other
                )
                .to_string(),
            ));
        }
    };
    let mut extra_headers = Vec::with_capacity(raw.extra_headers.len());
    for (name, value) in raw.extra_headers {
        if name.trim().is_empty() {
            return Err(invalid(
                t!(crate::extensions::strings::VALIDATION_EXTRA_HEADER_NAME_EMPTY).to_string(),
            ));
        }
        extra_headers.push((name, value));
    }
    if formats::resolve(&raw.format).is_none() {
        return Err(invalid(
            t!(
                crate::extensions::strings::VALIDATION_UNKNOWN_FORMAT,
                format = raw.format.as_str()
            )
            .to_string(),
        ));
    }
    let models = raw
        .models
        .into_iter()
        .map(parse_provider_model)
        .collect::<Result<Vec<_>, _>>()?;
    let format_rules = raw
        .format_rules
        .into_iter()
        .map(parse_format_rule)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ProviderDeclaration {
        id: raw.id,
        base_url: raw.base_url,
        format: raw.format,
        catalog_url: raw.catalog_url,
        catalog_reader: raw.catalog_reader,
        models,
        format_rules,
        auth,
        extra_headers,
    })
}

fn parse_provider_model(raw: RawProviderModel) -> Result<ModelEntry, ManifestError> {
    if raw.id.trim().is_empty() {
        return Err(ManifestError::InvalidProvider(
            t!(crate::extensions::strings::VALIDATION_MODEL_ID_EMPTY).to_string(),
        ));
    }
    let thinking_style = match raw.thinking_style.as_deref() {
        None => None,
        Some("effort") => Some(ThinkingStyle::Effort),
        Some("budget") => Some(ThinkingStyle::Budget),
        Some(other) => {
            return Err(ManifestError::InvalidProvider(
                t!(
                    crate::extensions::strings::VALIDATION_UNKNOWN_THINKING_STYLE,
                    style = other
                )
                .to_string(),
            ));
        }
    };
    if let Some(format) = raw.format.as_deref()
        && formats::resolve(format).is_none()
    {
        return Err(ManifestError::InvalidProvider(
            t!(
                crate::extensions::strings::VALIDATION_UNKNOWN_FORMAT,
                format = format
            )
            .to_string(),
        ));
    }
    Ok(ModelEntry {
        id: raw.id,
        display_name: raw.display_name,
        context_window: raw.context_window,
        output_limit: raw.output_limit,
        thinking_levels: raw.thinking_levels,
        thinking_style,
        input_image: raw.input_image,
        format: raw.format,
    })
}

fn parse_format_rule(raw: RawFormatRule) -> Result<FormatRule, ManifestError> {
    if raw.pattern.trim().is_empty() {
        return Err(ManifestError::InvalidProvider(
            t!(crate::extensions::strings::VALIDATION_FORMAT_PATTERN_EMPTY).to_string(),
        ));
    }
    if formats::resolve(&raw.format).is_none() {
        return Err(ManifestError::InvalidProvider(
            t!(
                crate::extensions::strings::VALIDATION_UNKNOWN_FORMAT,
                format = raw.format.as_str()
            )
            .to_string(),
        ));
    }
    Ok(FormatRule {
        pattern: raw.pattern,
        format: raw.format,
    })
}

fn parse_config_key(raw: &RawConfigKey) -> Result<ConfigKeyDecl, ManifestError> {
    let valid_name = !raw.name.is_empty()
        && raw
            .name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'));
    if !valid_name {
        return Err(ManifestError::InvalidConfigKey(
            t!(crate::extensions::strings::VALIDATION_NAME_CHARSET).to_string(),
        ));
    }
    if !matches!(
        raw.value_type.as_str(),
        "string" | "url" | "command" | "enum" | "bool" | "boolean" | "integer" | "int" | "float" | "number"
    ) {
        return Err(ManifestError::InvalidConfigKey(
            t!(
                crate::extensions::strings::VALIDATION_UNSUPPORTED_CONFIG_TYPE,
                value_type = raw.value_type.as_str()
            )
            .to_string(),
        ));
    }
    if raw.value_type == "enum" {
        if raw.options.is_empty() {
            return Err(ManifestError::InvalidConfigKey(
                t!(
                    crate::extensions::strings::VALIDATION_ENUM_OPTIONS_REQUIRED,
                    name = raw.name.as_str()
                )
                .to_string(),
            ));
        }
        if raw.options.iter().any(|opt| opt.trim().is_empty()) {
            return Err(ManifestError::InvalidConfigKey(
                t!(
                    crate::extensions::strings::VALIDATION_ENUM_OPTION_EMPTY,
                    name = raw.name.as_str()
                )
                .to_string(),
            ));
        }
    }
    if let (Some(min), Some(max)) = (raw.min, raw.max)
        && min > max
    {
        return Err(ManifestError::InvalidConfigKey(
            t!(
                crate::extensions::strings::VALIDATION_INTEGER_RANGE_INVALID,
                name = raw.name.as_str(),
                min = min,
                max = max
            )
            .to_string(),
        ));
    }
    Ok(ConfigKeyDecl {
        name: raw.name.clone(),
        label: raw.label.clone(),
        value_type: raw.value_type.clone(),
        required: raw.required,
        default: raw.default.clone(),
        options: raw.options.clone(),
        min: raw.min,
        max: raw.max,
        placeholder: raw.placeholder.clone(),
        description: raw.description.clone(),
    })
}

fn parse_secret(raw: &RawSecret) -> Result<SecretDecl, ManifestError> {
    let valid_name = !raw.name.is_empty()
        && raw
            .name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
    if !valid_name {
        return Err(ManifestError::InvalidSecret(
            t!(crate::extensions::strings::VALIDATION_SECRET_NAME_CHARSET).to_string(),
        ));
    }
    if raw
        .env_var
        .as_deref()
        .is_some_and(|value| value.trim().is_empty())
    {
        return Err(ManifestError::InvalidSecret(
            t!(crate::extensions::strings::VALIDATION_SECRET_ENV_VAR_EMPTY).to_string(),
        ));
    }
    if raw.hosts.is_empty() {
        return Err(ManifestError::InvalidSecret(
            t!(
                crate::extensions::strings::VALIDATION_SECRET_HOSTS_REQUIRED,
                name = raw.name.as_str()
            )
            .to_string(),
        ));
    }
    let mut hosts = Vec::with_capacity(raw.hosts.len());
    for host in &raw.hosts {
        let normalized = host.trim().to_ascii_lowercase();
        if normalized.is_empty() || normalized.chars().any(char::is_whitespace) {
            return Err(ManifestError::InvalidSecret(
                t!(
                    crate::extensions::strings::VALIDATION_SECRET_INVALID_HOST,
                    name = raw.name.as_str(),
                    host = host.as_str()
                )
                .to_string(),
            ));
        }
        hosts.push(normalized);
    }
    Ok(SecretDecl {
        name: raw.name.clone(),
        label: raw.label.clone(),
        required: raw.required,
        env_var: raw.env_var.clone(),
        hosts,
        description: raw.description.clone(),
    })
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
struct RawManifest {
    name: String,
    version: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    entry: Option<String>,
    #[serde(default = "default_true")]
    default_enabled: bool,
    #[serde(default)]
    role_priority: Option<i32>,
    #[serde(default)]
    primitives: Vec<String>,
    #[serde(default)]
    kinds: Vec<String>,
    #[serde(default)]
    provider: Option<RawProvider>,
    #[serde(default, rename = "config")]
    config: Vec<RawConfigKey>,
    #[serde(default, rename = "secrets")]
    secrets: Vec<RawSecret>,
}

#[derive(Deserialize)]
struct RawProvider {
    id: String,
    base_url: String,
    format: String,
    #[serde(default)]
    catalog_url: Option<String>,
    #[serde(default)]
    catalog_reader: Option<String>,
    #[serde(default)]
    models: Vec<RawProviderModel>,
    #[serde(default)]
    format_rules: Vec<RawFormatRule>,
    #[serde(default)]
    auth: Option<RawAuth>,
    #[serde(default)]
    extra_headers: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct RawProviderModel {
    id: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    context_window: Option<u64>,
    #[serde(default)]
    output_limit: Option<u64>,
    #[serde(default)]
    thinking_levels: Vec<String>,
    #[serde(default)]
    thinking_style: Option<String>,
    #[serde(default)]
    input_image: Option<bool>,
    #[serde(default)]
    format: Option<String>,
}

#[derive(Deserialize)]
struct RawFormatRule {
    pattern: String,
    format: String,
}

#[derive(Deserialize)]
struct RawAuth {
    kind: String,
    #[serde(default)]
    flow: Option<String>,
    #[serde(default)]
    header: Option<String>,
    #[serde(default)]
    prefix: Option<String>,
    #[serde(default)]
    env_var: Option<String>,
}

#[derive(Deserialize)]
struct RawConfigKey {
    #[serde(alias = "key")]
    name: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(rename = "type")]
    value_type: String,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    default: Option<String>,
    #[serde(default)]
    options: Vec<String>,
    #[serde(default)]
    min: Option<i64>,
    #[serde(default)]
    max: Option<i64>,
    #[serde(default)]
    placeholder: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Deserialize)]
struct RawSecret {
    name: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    env_var: Option<String>,
    #[serde(default)]
    hosts: Vec<String>,
    #[serde(default)]
    description: Option<String>,
}
