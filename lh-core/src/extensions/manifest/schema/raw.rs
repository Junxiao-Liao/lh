use std::collections::BTreeMap;

use serde::Deserialize;

pub(super) fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
pub(super) struct RawManifest {
    pub(super) name: String,
    pub(super) version: String,
    #[serde(default)]
    pub(super) description: Option<String>,
    #[serde(default)]
    pub(super) entry: Option<String>,
    #[serde(default = "default_true")]
    pub(super) default_enabled: bool,
    #[serde(default)]
    pub(super) primitives: Vec<String>,
    #[serde(default)]
    pub(super) kinds: Vec<String>,
    #[serde(default)]
    pub(super) provider: Option<RawProvider>,
    #[serde(default, rename = "config")]
    pub(super) config: Vec<RawConfigKey>,
    #[serde(default, rename = "secrets")]
    pub(super) secrets: Vec<RawSecret>,
    #[serde(default)]
    pub(super) web_service: Option<super::types::WebServiceDecl>,
}

#[derive(Deserialize)]
pub(super) struct RawProvider {
    pub(super) id: String,
    #[serde(default)]
    pub(super) display_name: Option<String>,
    pub(super) base_url: String,
    pub(super) format: String,
    #[serde(default)]
    pub(super) catalog_url: Option<String>,
    #[serde(default)]
    pub(super) catalog_reader: Option<String>,
    #[serde(default)]
    pub(super) models: Vec<RawProviderModel>,
    #[serde(default)]
    pub(super) model_facts: Vec<RawProviderModel>,
    #[serde(default)]
    pub(super) format_rules: Vec<RawFormatRule>,
    #[serde(default)]
    pub(super) auth: Option<RawAuth>,
    #[serde(default)]
    pub(super) extra_headers: BTreeMap<String, String>,
    #[serde(default)]
    pub(super) key_page: Option<String>,
    #[serde(default)]
    pub(super) key_check_url: Option<String>,
    #[serde(default)]
    pub(super) expects_reasoning_text: bool,
}

#[derive(Deserialize)]
pub(super) struct RawProviderModel {
    pub(super) id: String,
    #[serde(default)]
    pub(super) display_name: Option<String>,
    #[serde(default)]
    pub(super) context_window: Option<u64>,
    #[serde(default)]
    pub(super) output_limit: Option<u64>,
    #[serde(default)]
    pub(super) thinking_levels: Vec<String>,
    #[serde(default)]
    pub(super) thinking_style: Option<String>,
    #[serde(default)]
    pub(super) input_image: Option<bool>,
    #[serde(default)]
    pub(super) format: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct RawFormatRule {
    pub(super) pattern: String,
    pub(super) format: String,
}

#[derive(Deserialize)]
pub(super) struct RawAuth {
    pub(super) kind: String,
    #[serde(default)]
    pub(super) flow: Option<String>,
    #[serde(default)]
    pub(super) header: Option<String>,
    #[serde(default)]
    pub(super) prefix: Option<String>,
    #[serde(default)]
    pub(super) env_var: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct RawConfigKey {
    #[serde(alias = "key")]
    pub(super) name: String,
    #[serde(default)]
    pub(super) label: Option<String>,
    #[serde(rename = "type")]
    pub(super) value_type: String,
    #[serde(default)]
    pub(super) required: bool,
    #[serde(default)]
    pub(super) default: Option<String>,
    #[serde(default)]
    pub(super) options: Vec<String>,
    #[serde(default)]
    pub(super) min: Option<i64>,
    #[serde(default)]
    pub(super) max: Option<i64>,
    #[serde(default)]
    pub(super) placeholder: Option<String>,
    #[serde(default)]
    pub(super) description: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct RawSecret {
    pub(super) name: String,
    #[serde(default)]
    pub(super) label: Option<String>,
    #[serde(default)]
    pub(super) required: bool,
    #[serde(default)]
    pub(super) env_var: Option<String>,
    #[serde(default)]
    pub(super) hosts: Vec<String>,
    #[serde(default)]
    pub(super) description: Option<String>,
}
