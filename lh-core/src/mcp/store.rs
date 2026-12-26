use std::collections::BTreeMap;

use rust_i18n::t;

use crate::{
    configuration::WriteScope,
    store::{LazyDatabase, TimestampMs, begin_write_tx, failure},
};

use super::{
    error::McpError,
    orm::McpServerRow,
    strings::{STORE_DELETE, STORE_READ, STORE_WRITE},
    types::{INHERITED_IDLE_TIMEOUT_SECS, McpServerConfig, McpTransportKind, UnavailableServer},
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

    pub async fn list_unreadable(&self) -> Result<Vec<UnavailableServer>, McpError> {
        let global = read_rows(&self.user).await?;
        let project = read_rows(&self.project).await?;
        Ok(global
            .into_iter()
            .chain(project)
            .filter_map(|row| {
                let server = row.name.clone();
                let error = row_to_config(row, WriteScope::Global).err()?;
                Some(UnavailableServer {
                    server,
                    reason: error.to_string(),
                })
            })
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
        let idle = i64::try_from(config.idle_timeout_secs).unwrap_or(i64::MAX);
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
    let rows = read_rows(database).await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| row_to_config(row, scope).ok())
        .collect())
}

async fn read_rows(database: &LazyDatabase) -> Result<Vec<McpServerRow>, McpError> {
    let Some(mut db) = database.existing().await? else {
        return Ok(Vec::new());
    };
    McpServerRow::all()
        .order_by(McpServerRow::fields().name().asc())
        .exec(&mut *db)
        .await
        .map_err(failure::<McpError>(
            database.path(),
            t!(STORE_READ).to_string(),
        ))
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
    let idle_timeout_secs =
        u64::try_from(row.idle_timeout_secs).unwrap_or(INHERITED_IDLE_TIMEOUT_SECS);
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
