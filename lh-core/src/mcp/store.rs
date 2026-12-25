use std::collections::BTreeMap;

use rust_i18n::t;
use serde_json::Value as Json;

use crate::{
    configuration::WriteScope,
    store::{LazyDatabase, TimestampMs, begin_write_tx, failure},
};

use super::{
    error::McpError,
    orm::McpServerRow,
    strings::{
        FIELD_ITEMS_NOT_TEXT, FIELD_NOT_LIST, FIELD_NOT_TEXT, FIELD_NOT_TEXT_MAP,
        SERVER_NOT_OBJECT, SERVERS_NOT_OBJECT, STORE_DELETE, STORE_READ, STORE_WRITE,
    },
    types::{
        INHERITED_IDLE_TIMEOUT_SECS, McpServerConfig, McpTransportKind, bounded_idle_timeout_secs,
        validate_server_name,
    },
};

#[derive(Clone)]
pub struct McpServerStore {
    project: LazyDatabase,
    user: LazyDatabase,
}

impl McpServerStore {
    pub(crate) fn new(project: LazyDatabase, user: LazyDatabase) -> Self {
        Self { project, user }
    }

    pub async fn list_merged(&self) -> Result<Vec<McpServerConfig>, McpError> {
        let mut merged = BTreeMap::new();
        for server in read_all(&self.user, WriteScope::Global).await? {
            merged.insert(server.name.clone(), server);
        }
        for server in read_all(&self.project, WriteScope::Project).await? {
            merged.insert(server.name.clone(), server);
        }
        Ok(merged.into_values().collect())
    }

    pub async fn list_enabled(&self) -> Result<Vec<McpServerConfig>, McpError> {
        Ok(self
            .list_merged()
            .await?
            .into_iter()
            .filter(|server| server.enabled)
            .collect())
    }

    pub async fn has_enabled_servers(&self) -> Result<bool, McpError> {
        Ok(!self.list_enabled().await?.is_empty())
    }

    pub async fn list_scope(&self, scope: WriteScope) -> Result<Vec<McpServerConfig>, McpError> {
        read_all(self.target(scope), scope).await
    }

    pub async fn definitions_in_every_scope(
        &self,
        name: &str,
    ) -> Result<Vec<McpServerConfig>, McpError> {
        let project = read_one(&self.project, WriteScope::Project, name).await?;
        let global = read_one(&self.user, WriteScope::Global, name).await?;
        Ok(project.into_iter().chain(global).collect())
    }

    pub async fn get(&self, name: &str) -> Result<Option<McpServerConfig>, McpError> {
        if let Some(server) = read_one(&self.project, WriteScope::Project, name).await? {
            return Ok(Some(server));
        }
        read_one(&self.user, WriteScope::Global, name).await
    }

    pub async fn put(
        &self,
        scope: WriteScope,
        config: &McpServerConfig,
        now: TimestampMs,
    ) -> Result<(), McpError> {
        config.validate()?;
        let target = self.target(scope);
        let mut db = target.writable().await?;
        let args_json = if config.args.is_empty() {
            None
        } else {
            Some(
                serde_json::to_string(&config.args).map_err(|error| McpError::InvalidJson {
                    detail: error.to_string(),
                })?,
            )
        };
        let env_json = if config.env.is_empty() {
            None
        } else {
            Some(
                serde_json::to_string(&config.env).map_err(|error| McpError::InvalidJson {
                    detail: error.to_string(),
                })?,
            )
        };
        let headers_json = if config.headers.is_empty() {
            None
        } else {
            Some(
                serde_json::to_string(&config.headers).map_err(|error| McpError::InvalidJson {
                    detail: error.to_string(),
                })?,
            )
        };
        let idle = bounded_idle_timeout_secs(config.idle_timeout_secs) as i64;
        McpServerRow::upsert_by_name(config.name.clone())
            .transport(config.transport.as_str().to_owned())
            .command(config.command.clone())
            .args_json(args_json)
            .env_json(env_json)
            .cwd(config.cwd.clone())
            .url(config.url.clone())
            .headers_json(headers_json)
            .enabled(config.enabled)
            .idle_timeout_secs(idle)
            .description(config.description.clone())
            .updated_at_ms(now)
            .exec(&mut *db)
            .await
            .map_err(failure::<McpError>(
                target.path(),
                t!(STORE_WRITE).to_string(),
            ))?;
        Ok(())
    }

    pub async fn set_enabled(
        &self,
        scope: WriteScope,
        name: &str,
        enabled: bool,
        now: TimestampMs,
    ) -> Result<bool, McpError> {
        let target = self.target(scope);
        let Some(mut db) = target.existing().await? else {
            return Ok(false);
        };
        let mut tx = begin_write_tx(&mut db).await.map_err(failure::<McpError>(
            target.path(),
            t!(STORE_WRITE).to_string(),
        ))?;
        let existing = McpServerRow::filter_by_name(name.to_owned())
            .exec(&mut tx)
            .await
            .map_err(failure::<McpError>(
                target.path(),
                t!(STORE_READ).to_string(),
            ))?;
        if existing.is_empty() {
            tx.commit().await.map_err(failure::<McpError>(
                target.path(),
                t!(STORE_WRITE).to_string(),
            ))?;
            return Ok(false);
        }
        McpServerRow::filter_by_name(name.to_owned())
            .update()
            .enabled(enabled)
            .updated_at_ms(now)
            .exec(&mut tx)
            .await
            .map_err(failure::<McpError>(
                target.path(),
                t!(STORE_WRITE).to_string(),
            ))?;
        tx.commit().await.map_err(failure::<McpError>(
            target.path(),
            t!(STORE_WRITE).to_string(),
        ))?;
        Ok(true)
    }

    pub async fn remove(&self, scope: WriteScope, name: &str) -> Result<bool, McpError> {
        let target = self.target(scope);
        let Some(mut db) = target.existing().await? else {
            return Ok(false);
        };
        let mut tx = begin_write_tx(&mut db).await.map_err(failure::<McpError>(
            target.path(),
            t!(STORE_DELETE).to_string(),
        ))?;
        let existing = McpServerRow::filter_by_name(name.to_owned())
            .exec(&mut tx)
            .await
            .map_err(failure::<McpError>(
                target.path(),
                t!(STORE_READ).to_string(),
            ))?;
        if existing.is_empty() {
            tx.commit().await.map_err(failure::<McpError>(
                target.path(),
                t!(STORE_DELETE).to_string(),
            ))?;
            return Ok(false);
        }
        McpServerRow::filter_by_name(name.to_owned())
            .delete()
            .exec(&mut tx)
            .await
            .map_err(failure::<McpError>(
                target.path(),
                t!(STORE_DELETE).to_string(),
            ))?;
        tx.commit().await.map_err(failure::<McpError>(
            target.path(),
            t!(STORE_DELETE).to_string(),
        ))?;
        Ok(true)
    }

    fn target(&self, scope: WriteScope) -> &LazyDatabase {
        match scope {
            WriteScope::Project => &self.project,
            WriteScope::Global => &self.user,
        }
    }
}

async fn read_one(
    database: &LazyDatabase,
    scope: WriteScope,
    name: &str,
) -> Result<Option<McpServerConfig>, McpError> {
    let Some(mut db) = database.existing().await? else {
        return Ok(None);
    };
    let rows = McpServerRow::filter_by_name(name.to_owned())
        .exec(&mut *db)
        .await
        .map_err(failure::<McpError>(
            database.path(),
            t!(STORE_READ).to_string(),
        ))?;
    rows.into_iter()
        .next()
        .map(|row| row_to_config(row, scope))
        .transpose()
}

async fn read_all(
    database: &LazyDatabase,
    scope: WriteScope,
) -> Result<Vec<McpServerConfig>, McpError> {
    let Some(mut db) = database.existing().await? else {
        return Ok(Vec::new());
    };
    let rows = McpServerRow::all()
        .order_by(McpServerRow::fields().name().asc())
        .exec(&mut *db)
        .await
        .map_err(failure::<McpError>(
            database.path(),
            t!(STORE_READ).to_string(),
        ))?;
    let mut configs = Vec::with_capacity(rows.len());
    for row in rows {
        if let Ok(config) = row_to_config(row, scope) {
            configs.push(config);
        }
    }
    Ok(configs)
}

fn row_to_config(row: McpServerRow, scope: WriteScope) -> Result<McpServerConfig, McpError> {
    let transport =
        McpTransportKind::parse(&row.transport).ok_or_else(|| McpError::InvalidTransport {
            transport: row.transport.clone(),
        })?;
    let args: Vec<String> = row
        .args_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|error| McpError::InvalidJson {
            detail: error.to_string(),
        })?
        .unwrap_or_default();
    let env: BTreeMap<String, String> = row
        .env_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|error| McpError::InvalidJson {
            detail: error.to_string(),
        })?
        .unwrap_or_default();
    let headers: BTreeMap<String, String> = row
        .headers_json
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|error| McpError::InvalidJson {
            detail: error.to_string(),
        })?
        .unwrap_or_default();
    let idle_timeout_secs = u64::try_from(row.idle_timeout_secs)
        .map_or(INHERITED_IDLE_TIMEOUT_SECS, bounded_idle_timeout_secs);
    Ok(McpServerConfig {
        name: row.name,
        transport,
        command: row.command,
        args,
        env,
        cwd: row.cwd,
        url: row.url,
        headers,
        enabled: row.enabled,
        idle_timeout_secs,
        description: row.description,
        scope,
        updated_at_ms: row.updated_at_ms,
    })
}

pub fn parse_mcp_json_servers(
    text: &str,
    scope: WriteScope,
    now: TimestampMs,
) -> Result<Vec<McpServerConfig>, McpError> {
    let root: Json = serde_json::from_str(text).map_err(|error| McpError::InvalidJson {
        detail: error.to_string(),
    })?;
    let servers_obj = root
        .get("mcpServers")
        .or_else(|| root.get("servers"))
        .and_then(Json::as_object)
        .ok_or_else(|| McpError::InvalidField {
            field: "mcpServers".to_owned(),
            detail: t!(SERVERS_NOT_OBJECT).to_string(),
        })?;
    let mut configs = Vec::with_capacity(servers_obj.len());
    for (name, value) in servers_obj {
        validate_server_name(name)?;
        let obj = value.as_object().ok_or_else(|| McpError::InvalidField {
            field: name.clone(),
            detail: t!(SERVER_NOT_OBJECT).to_string(),
        })?;
        let explicit_transport = obj
            .get("type")
            .or_else(|| obj.get("transport"))
            .and_then(Json::as_str);
        let url = obj
            .get("url")
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        let command = obj
            .get("command")
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        let transport = match explicit_transport {
            Some(raw) => {
                McpTransportKind::parse(raw).ok_or_else(|| McpError::InvalidTransport {
                    transport: raw.to_owned(),
                })?
            }
            None if url.is_some() => McpTransportKind::Http,
            None => McpTransportKind::Stdio,
        };
        let args = read_string_array(obj.get("args"), name)?;
        let env = read_string_map(obj.get("env"), name)?;
        let headers = read_string_map(obj.get("headers"), name)?;
        let cwd = obj
            .get("cwd")
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        let description = obj
            .get("description")
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        let enabled = !obj.get("disabled").and_then(Json::as_bool).unwrap_or(false)
            && obj.get("enabled").and_then(Json::as_bool).unwrap_or(true);
        let idle_timeout_secs = obj
            .get("idle_timeout_secs")
            .and_then(Json::as_u64)
            .map_or(INHERITED_IDLE_TIMEOUT_SECS, bounded_idle_timeout_secs);
        let config = McpServerConfig {
            name: name.clone(),
            transport,
            command,
            args,
            env,
            cwd,
            url,
            headers,
            enabled,
            idle_timeout_secs,
            description,
            scope,
            updated_at_ms: now,
        };
        config.validate()?;
        configs.push(config);
    }
    Ok(configs)
}

fn read_string_array(value: Option<&Json>, server: &str) -> Result<Vec<String>, McpError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let array = value.as_array().ok_or_else(|| McpError::InvalidField {
        field: format!("{server}.args"),
        detail: t!(FIELD_NOT_LIST).to_string(),
    })?;
    let mut out = Vec::with_capacity(array.len());
    for item in array {
        let text = item.as_str().ok_or_else(|| McpError::InvalidField {
            field: format!("{server}.args"),
            detail: t!(FIELD_ITEMS_NOT_TEXT).to_string(),
        })?;
        out.push(text.to_owned());
    }
    Ok(out)
}

fn read_string_map(
    value: Option<&Json>,
    server: &str,
) -> Result<BTreeMap<String, String>, McpError> {
    let Some(value) = value else {
        return Ok(BTreeMap::new());
    };
    let obj = value.as_object().ok_or_else(|| McpError::InvalidField {
        field: server.to_owned(),
        detail: t!(FIELD_NOT_TEXT_MAP).to_string(),
    })?;
    let mut out = BTreeMap::new();
    for (key, item) in obj {
        let text = item.as_str().ok_or_else(|| McpError::InvalidField {
            field: format!("{server}.{key}"),
            detail: t!(FIELD_NOT_TEXT).to_string(),
        })?;
        out.insert(key.clone(), text.to_owned());
    }
    Ok(out)
}
