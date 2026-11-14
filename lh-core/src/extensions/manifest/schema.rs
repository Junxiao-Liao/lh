//! The extension manifest: typed vocabulary and pure TOML validation. The
//! manifest is parsed as data and never executed; it is the review copy of an
//! extension's declared primitives, capability kinds, provider and config keys.

use rust_i18n::t;
use serde::Deserialize;

use crate::{
    extensions::strings::{
        MANIFEST_EMPTY_FIELD, MANIFEST_INVALID_CONFIG_KEY, MANIFEST_INVALID_PROVIDER,
        MANIFEST_INVALID_TOML, MANIFEST_UNKNOWN_KIND, MANIFEST_UNKNOWN_PRIMITIVE,
    },
    provider::{AuthEntry, ProviderDeclaration},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    pub entry: String,
    pub primitives: Vec<Primitive>,
    pub kinds: Vec<Kind>,
    pub provider: Option<ProviderDeclaration>,
    pub config_keys: Vec<ConfigKeyDecl>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primitive {
    Exec,
    ReadFile,
    WriteFile,
    Log,
    Time,
    Fetch,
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

/// An extension-declared configuration key, parsed as data. Registration into
/// the configuration engine arrives with its first consumer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigKeyDecl {
    pub name: String,
    pub value_type: String,
    pub default: Option<String>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestError {
    InvalidToml(String),
    EmptyField(&'static str),
    UnknownPrimitive(String),
    UnknownKind(String),
    InvalidProvider(String),
    InvalidConfigKey(String),
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::InvalidToml(detail) => {
                t!(MANIFEST_INVALID_TOML, detail = detail.as_str()).to_string()
            }
            Self::EmptyField(field) => t!(MANIFEST_EMPTY_FIELD, field = field).to_string(),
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
    if raw.entry.is_empty() {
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
    Ok(Manifest {
        name: raw.name,
        version: raw.version,
        description: raw.description,
        entry: raw.entry,
        primitives,
        kinds,
        provider,
        config_keys,
    })
}

fn parse_provider(raw: RawProvider) -> Result<ProviderDeclaration, ManifestError> {
    let invalid = |detail: String| ManifestError::InvalidProvider(detail);
    if raw.id.is_empty() {
        return Err(invalid("id must not be empty".into()));
    }
    if raw.base_url.is_empty() {
        return Err(invalid("base_url must not be empty".into()));
    }
    if raw.format.is_empty() {
        return Err(invalid("format must not be empty".into()));
    }
    if raw.catalog_url.is_empty() {
        return Err(invalid("catalog_url must not be empty".into()));
    }
    if raw.catalog_reader.is_empty() {
        return Err(invalid("catalog_reader must not be empty".into()));
    }
    if raw.auth.is_empty() {
        return Err(invalid("at least one auth entry is required".into()));
    }
    let auth = raw
        .auth
        .iter()
        .map(|entry| match entry.kind.as_str() {
            "api-key" => Ok(AuthEntry::ApiKey),
            "login" => {
                let flow = entry
                    .flow
                    .clone()
                    .filter(|flow| !flow.is_empty())
                    .ok_or_else(|| invalid("login auth requires a non-empty flow".into()))?;
                Ok(AuthEntry::Login { flow })
            }
            other => Err(invalid(format!("unknown auth kind {other}"))),
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ProviderDeclaration {
        id: raw.id,
        base_url: raw.base_url,
        format: raw.format,
        catalog_url: raw.catalog_url,
        catalog_reader: raw.catalog_reader,
        auth,
    })
}

fn parse_config_key(raw: &RawConfigKey) -> Result<ConfigKeyDecl, ManifestError> {
    if raw.name.is_empty() {
        return Err(ManifestError::InvalidConfigKey(
            "name must not be empty".into(),
        ));
    }
    if raw.value_type.is_empty() {
        return Err(ManifestError::InvalidConfigKey(
            "type must not be empty".into(),
        ));
    }
    Ok(ConfigKeyDecl {
        name: raw.name.clone(),
        value_type: raw.value_type.clone(),
        default: raw.default.clone(),
        description: raw.description.clone(),
    })
}

#[derive(Deserialize)]
struct RawManifest {
    name: String,
    version: String,
    #[serde(default)]
    description: Option<String>,
    entry: String,
    #[serde(default)]
    primitives: Vec<String>,
    #[serde(default)]
    kinds: Vec<String>,
    #[serde(default)]
    provider: Option<RawProvider>,
    #[serde(default, rename = "config")]
    config: Vec<RawConfigKey>,
}

#[derive(Deserialize)]
struct RawProvider {
    id: String,
    base_url: String,
    format: String,
    catalog_url: String,
    catalog_reader: String,
    #[serde(default)]
    auth: Vec<RawAuth>,
}

#[derive(Deserialize)]
struct RawAuth {
    kind: String,
    #[serde(default)]
    flow: Option<String>,
}

#[derive(Deserialize)]
struct RawConfigKey {
    name: String,
    #[serde(rename = "type")]
    value_type: String,
    #[serde(default)]
    default: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    const MINIMAL: &str = r#"
name = "example"
version = "0.1.0"
entry = "main.scm"
primitives = ["exec", "log"]
kinds = ["tool", "hook"]
"#;

    #[test]
    fn a_minimal_manifest_parses() {
        let manifest = parse(MINIMAL).unwrap();
        assert_eq!(manifest.name, "example");
        assert_eq!(manifest.primitives, vec![Primitive::Exec, Primitive::Log]);
        assert_eq!(manifest.kinds, vec![Kind::Tool, Kind::Hook]);
        assert!(manifest.provider.is_none());
    }

    #[test]
    fn a_provider_declaration_parses_as_data() {
        let text = format!(
            "{MINIMAL}\n[provider]\nid = \"acme\"\nbase_url = \"https://api.acme.example/v1\"\nformat = \"chat-completions\"\ncatalog_url = \"https://api.acme.example/v1/models\"\ncatalog_reader = \"openai-compatible\"\n[[provider.auth]]\nkind = \"api-key\"\n[[provider.auth]]\nkind = \"login\"\nflow = \"openai-subscription\"\n"
        );
        let manifest = parse(&text).unwrap();
        let provider = manifest.provider.unwrap();
        assert_eq!(provider.id, "acme");
        assert_eq!(
            provider.auth,
            vec![
                AuthEntry::ApiKey,
                AuthEntry::Login {
                    flow: "openai-subscription".into()
                }
            ]
        );
    }

    #[test]
    fn unknown_primitives_and_kinds_fail_by_name() {
        let text =
            "name = \"x\"\nversion = \"1\"\nentry = \"m.scm\"\nprimitives = [\"teleport\"]\n";
        assert!(
            matches!(parse(text), Err(ManifestError::UnknownPrimitive(name)) if name == "teleport")
        );
        let text = "name = \"x\"\nversion = \"1\"\nentry = \"m.scm\"\nkinds = [\"widget\"]\n";
        assert!(matches!(parse(text), Err(ManifestError::UnknownKind(name)) if name == "widget"));
    }

    #[test]
    fn malformed_toml_and_empty_fields_fail() {
        assert!(matches!(
            parse("not = = toml"),
            Err(ManifestError::InvalidToml(_))
        ));
        assert!(matches!(
            parse("name = \"\"\nversion = \"1\"\nentry = \"m.scm\"\n"),
            Err(ManifestError::EmptyField("name"))
        ));
    }
}
