use std::collections::{BTreeMap, BTreeSet};

use rust_i18n::t;
use serde_json::{Map, Value as Json};

use crate::{configuration::WriteScope, store::TimestampMs};

use super::{
    error::McpError,
    strings::{
        FIELD_ITEMS_NOT_TEXT, FIELD_NOT_LIST, FIELD_NOT_TEXT, FIELD_NOT_TEXT_MAP,
        SERVER_NOT_OBJECT, SERVERS_NOT_OBJECT,
    },
    types::{
        INHERITED_IDLE_TIMEOUT_SECS, LONGEST_SERVER_NAME, McpServerConfig, McpTransportKind,
        UnavailableServer, validate_server_name,
    },
};

const NAME_OF_A_SERVER_WITHOUT_USABLE_LETTERS: &str = "server";

pub struct RenamedServer {
    pub name_in_file: String,
    pub name: String,
}

#[derive(Default)]
pub struct McpServerImport {
    pub servers: Vec<McpServerConfig>,
    pub renamed: Vec<RenamedServer>,
    pub skipped: Vec<UnavailableServer>,
}

pub fn parse_mcp_json_servers(
    text: &str,
    scope: WriteScope,
    now: TimestampMs,
) -> Result<McpServerImport, McpError> {
    let root: Json = serde_json::from_str(text).map_err(|error| McpError::InvalidJson {
        detail: error.to_string(),
    })?;
    let entries = root
        .get("mcpServers")
        .or_else(|| root.get("servers"))
        .and_then(Json::as_object)
        .ok_or_else(|| McpError::InvalidField {
            field: "mcpServers".to_owned(),
            detail: t!(SERVERS_NOT_OBJECT).to_string(),
        })?;
    let mut taken_names: BTreeSet<String> = entries
        .keys()
        .filter(|name| validate_server_name(name).is_ok())
        .cloned()
        .collect();
    let mut import = McpServerImport::default();
    for (name_in_file, entry) in entries {
        match read_server(name_in_file, entry, scope, now) {
            Ok(mut server) => {
                if validate_server_name(name_in_file).is_err() {
                    server.name = free_name(name_in_file, &taken_names);
                    taken_names.insert(server.name.clone());
                    import.renamed.push(RenamedServer {
                        name_in_file: name_in_file.clone(),
                        name: server.name.clone(),
                    });
                }
                import.servers.push(server);
            }
            Err(error) => import.skipped.push(UnavailableServer {
                server: name_in_file.clone(),
                reason: error.to_string(),
            }),
        }
    }
    Ok(import)
}

fn free_name(name_in_file: &str, taken_names: &BTreeSet<String>) -> String {
    let usable = name_in_file
        .split(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let usable = if usable.is_empty() {
        NAME_OF_A_SERVER_WITHOUT_USABLE_LETTERS
    } else {
        &usable
    };
    let with_ending = |ending: String| {
        let kept = LONGEST_SERVER_NAME - ending.len();
        usable.chars().take(kept).chain(ending.chars()).collect()
    };
    std::iter::once(String::new())
        .chain((2..).map(|number: usize| format!("-{number}")))
        .map(with_ending)
        .find(|name| !taken_names.contains(name))
        .unwrap_or_default()
}

fn read_server(
    name: &str,
    entry: &Json,
    scope: WriteScope,
    now: TimestampMs,
) -> Result<McpServerConfig, McpError> {
    let entry = entry.as_object().ok_or_else(|| McpError::InvalidField {
        field: name.to_owned(),
        detail: t!(SERVER_NOT_OBJECT).to_string(),
    })?;
    let url = text_field(entry, "url");
    let transport = match entry
        .get("type")
        .or_else(|| entry.get("transport"))
        .and_then(Json::as_str)
    {
        Some(raw) => McpTransportKind::parse(raw).ok_or_else(|| McpError::InvalidTransport {
            transport: raw.to_owned(),
        })?,
        None if url.is_some() => McpTransportKind::Http,
        None => McpTransportKind::Stdio,
    };
    let flag = |field: &str| entry.get(field).and_then(Json::as_bool);
    let server = McpServerConfig {
        name: name.to_owned(),
        transport,
        command: text_field(entry, "command"),
        args: read_texts(entry.get("args"), name)?,
        env: read_text_map(entry.get("env"), name)?,
        cwd: text_field(entry, "cwd"),
        url,
        headers: read_text_map(entry.get("headers"), name)?,
        enabled: !flag("disabled").unwrap_or(false) && flag("enabled").unwrap_or(true),
        idle_timeout_secs: entry
            .get("idle_timeout_secs")
            .and_then(Json::as_u64)
            .unwrap_or(INHERITED_IDLE_TIMEOUT_SECS),
        description: text_field(entry, "description"),
        scope,
        updated_at_ms: now,
    };
    server.validate_target()?;
    Ok(server)
}

fn text_field(entry: &Map<String, Json>, field: &str) -> Option<String> {
    entry
        .get(field)
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn read_texts(value: Option<&Json>, server: &str) -> Result<Vec<String>, McpError> {
    let invalid = |detail: &str| McpError::InvalidField {
        field: format!("{server}.args"),
        detail: t!(detail).to_string(),
    };
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(Vec::new());
    };
    value
        .as_array()
        .ok_or_else(|| invalid(FIELD_NOT_LIST))?
        .iter()
        .map(|item| text_of(item).ok_or_else(|| invalid(FIELD_ITEMS_NOT_TEXT)))
        .collect()
}

fn read_text_map(value: Option<&Json>, server: &str) -> Result<BTreeMap<String, String>, McpError> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(BTreeMap::new());
    };
    value
        .as_object()
        .ok_or_else(|| McpError::InvalidField {
            field: server.to_owned(),
            detail: t!(FIELD_NOT_TEXT_MAP).to_string(),
        })?
        .iter()
        .map(|(key, item)| {
            text_of(item)
                .map(|text| (key.clone(), text))
                .ok_or_else(|| McpError::InvalidField {
                    field: format!("{server}.{key}"),
                    detail: t!(FIELD_NOT_TEXT).to_string(),
                })
        })
        .collect()
}

fn text_of(value: &Json) -> Option<String> {
    match value {
        Json::String(text) => Some(text.clone()),
        Json::Number(_) | Json::Bool(_) => Some(value.to_string()),
        _ => None,
    }
}
