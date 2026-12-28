use rust_i18n::t;
use serde::Deserialize;

use crate::{
    extensions::strings::{
        MANIFEST_EMPTY_FIELD, MANIFEST_ENTRY_REQUIRED, MANIFEST_INVALID_CONFIG_KEY,
        MANIFEST_INVALID_PROVIDER, MANIFEST_INVALID_SECRET, MANIFEST_INVALID_TOML,
        MANIFEST_UNKNOWN_KIND, MANIFEST_UNKNOWN_PRIMITIVE,
    },
    provider::ProviderDeclaration,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    pub entry: Option<String>,
    pub default_enabled: bool,
    pub primitives: Vec<Primitive>,
    pub kinds: Vec<Kind>,
    pub provider: Option<ProviderDeclaration>,
    pub config_keys: Vec<ConfigKeyDecl>,
    pub secrets: Vec<SecretDecl>,
    pub web_service: Option<WebServiceDecl>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct WebServiceDecl {
    pub name: String,
    pub key_page: Option<String>,
    pub key_check: Option<WebServiceKeyCheck>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct WebServiceKeyCheck {
    pub address: String,
    pub header: String,
    #[serde(default)]
    pub before_key: String,
}

impl Manifest {
    pub(crate) fn config_key_names(&self) -> Vec<String> {
        self.config_keys
            .iter()
            .map(|decl| decl.name.clone())
            .collect()
    }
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

    pub(super) fn parse(text: &str) -> Option<Self> {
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

    pub(super) fn parse(text: &str) -> Option<Self> {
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
