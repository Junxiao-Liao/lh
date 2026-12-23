use rust_i18n::t;
use std::{collections::HashSet, path::Path};

use super::{
    DatabaseError,
    connect::{begin_write_tx, failure},
};

pub(crate) const SCHEMA_VERSION: i64 = 4;

const CREATE_EXTENSION_STATE_SQL: &str = "CREATE TABLE IF NOT EXISTS extension_state (ext_name TEXT PRIMARY KEY NOT NULL, enabled INTEGER NOT NULL, source_kind TEXT NOT NULL, updated_at_ms INTEGER NOT NULL)";
const CREATE_MCP_SERVERS_SQL: &str = "CREATE TABLE IF NOT EXISTS mcp_servers (name TEXT PRIMARY KEY NOT NULL, transport TEXT NOT NULL, command TEXT, args_json TEXT, env_json TEXT, cwd TEXT, url TEXT, headers_json TEXT, enabled INTEGER NOT NULL, idle_timeout_secs INTEGER NOT NULL, description TEXT, updated_at_ms INTEGER NOT NULL)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DbSchemaKind {
    Project,
    User,
    Auth,
    Session,
    DeepResearch,
}

pub(crate) async fn read_user_version(
    db: &mut toasty::Db,
    path: &Path,
    operation: &str,
) -> Result<i64, DatabaseError> {
    let rows = toasty::sql::query("PRAGMA user_version")
        .exec(db)
        .await
        .map_err(failure::<DatabaseError>(path, operation))?;
    let version = rows
        .first()
        .and_then(|row| row.as_record())
        .and_then(|record| record.fields.first())
        .and_then(value_as_i64)
        .unwrap_or(0);
    Ok(version)
}

pub(crate) async fn ensure_schema_version(
    db: &mut toasty::Db,
    path: &Path,
    operation: &str,
    kind: DbSchemaKind,
) -> Result<bool, DatabaseError> {
    let version = read_user_version(db, path, operation).await?;
    if version > SCHEMA_VERSION {
        return Err(DatabaseError::UnsupportedSchemaVersion {
            path: path.to_path_buf(),
            found: version,
            supported: SCHEMA_VERSION,
        });
    }
    if version == SCHEMA_VERSION {
        if matches!(kind, DbSchemaKind::Project | DbSchemaKind::User) {
            let mut tx = begin_write_tx(db)
                .await
                .map_err(failure::<DatabaseError>(path, operation))?;
            let result = async {
                if !table_exists(&mut tx, "extension_state").await? {
                    execute(&mut tx, CREATE_EXTENSION_STATE_SQL).await?;
                }
                if !table_exists(&mut tx, "mcp_servers").await? {
                    execute(&mut tx, CREATE_MCP_SERVERS_SQL).await?;
                }
                Ok::<(), toasty::Error>(())
            }
            .await;
            if let Err(error) = result {
                let _ = tx.rollback().await;
                return Err(failure::<DatabaseError>(path, operation)(error));
            }
            tx.commit()
                .await
                .map_err(failure::<DatabaseError>(path, operation))?;
        }
        return Ok(false);
    }
    if version == 0 {
        ensure_initial_schema_tables(db, path, operation).await?;
        let mut tx = begin_write_tx(db)
            .await
            .map_err(failure::<DatabaseError>(path, operation))?;
        let result = async {
            if matches!(kind, DbSchemaKind::Project | DbSchemaKind::User) {
                execute(&mut tx, CREATE_EXTENSION_STATE_SQL).await?;
                execute(&mut tx, CREATE_MCP_SERVERS_SQL).await?;
            }
            execute(&mut tx, &format!("PRAGMA user_version = {SCHEMA_VERSION}")).await
        }
        .await;
        if let Err(error) = result {
            let _ = tx.rollback().await;
            return Err(failure::<DatabaseError>(path, operation)(error));
        }
        tx.commit()
            .await
            .map_err(failure::<DatabaseError>(path, operation))?;
        return Ok(true);
    }
    apply_migrations(db, path, operation, version, kind).await?;
    Ok(false)
}

pub(crate) async fn ensure_initial_schema_tables(
    db: &mut toasty::Db,
    path: &Path,
    operation: &str,
) -> Result<(), DatabaseError> {
    let rows = toasty::sql::query("SELECT name FROM sqlite_master WHERE type = 'table'")
        .exec(db)
        .await
        .map_err(failure::<DatabaseError>(path, operation))?;
    let existing: HashSet<String> = rows
        .iter()
        .filter_map(|row| row.as_record())
        .filter_map(|record| record.fields.first())
        .filter_map(value_as_string)
        .filter(|name| !name.starts_with("sqlite_") && !name.starts_with("__toasty_"))
        .collect();
    if existing.is_empty() {
        db.push_schema()
            .await
            .map_err(failure::<DatabaseError>(path, operation))?;
        return Ok(());
    }
    let expected: Vec<String> = db
        .schema()
        .db
        .tables
        .iter()
        .map(|table| table.name.clone())
        .collect();
    for table in expected {
        if !existing.contains(&table) {
            let message = t!(
                super::strings::INCOMPLETE_SCHEMA,
                path = path.display().to_string(),
                table = table.as_str()
            )
            .to_string();
            return Err(DatabaseError::Database {
                path: path.to_path_buf(),
                operation: operation.to_owned(),
                source: toasty::Error::from_args(format_args!("{message}")),
            });
        }
    }
    Ok(())
}

async fn apply_migrations(
    db: &mut toasty::Db,
    path: &Path,
    operation: &str,
    from_version: i64,
    kind: DbSchemaKind,
) -> Result<(), DatabaseError> {
    if !matches!(from_version, 1 | 2 | 3) {
        return Err(DatabaseError::UnsupportedSchemaVersion {
            path: path.to_path_buf(),
            found: from_version,
            supported: SCHEMA_VERSION,
        });
    }
    let mut tx = begin_write_tx(db)
        .await
        .map_err(failure::<DatabaseError>(path, operation))?;
    let result = async {
        if from_version == 1 {
            apply_v1_migration(&mut tx, kind).await?;
        }
        if from_version <= 2 {
            apply_v2_migration(&mut tx, kind).await?;
        }
        apply_v3_migration(&mut tx, kind).await
    }
    .await;
    if let Err(error) = result {
        let _ = tx.rollback().await;
        return Err(failure::<DatabaseError>(path, operation)(error));
    }
    tx.commit()
        .await
        .map_err(failure::<DatabaseError>(path, operation))?;
    Ok(())
}

async fn apply_v1_migration(
    tx: &mut toasty::Transaction<'_>,
    kind: DbSchemaKind,
) -> toasty::Result<()> {
    match kind {
        DbSchemaKind::Session => migrate_session_v1(tx).await?,
        DbSchemaKind::DeepResearch => migrate_deep_research_v1(tx).await?,
        DbSchemaKind::Project => {
            migrate_project_v1(tx).await?;
            migrate_configuration_v1(tx).await?;
        }
        DbSchemaKind::User => migrate_configuration_v1(tx).await?,
        DbSchemaKind::Auth => {}
    }
    toasty::sql::query("PRAGMA user_version = 2")
        .exec(tx)
        .await?;
    Ok(())
}

async fn apply_v2_migration(
    tx: &mut toasty::Transaction<'_>,
    kind: DbSchemaKind,
) -> toasty::Result<()> {
    match kind {
        DbSchemaKind::DeepResearch => {
            if table_exists(tx, "deep_research_passage").await? {
                let deep_prefix = crate::project_state::legacy_deep_research_prefix();
                let research_prefix = crate::project_state::legacy_research_prefix();
                execute(
                    tx,
                    &format!(
                        "UPDATE deep_research_passage SET file_rel_path = 'deep_research/' || substr(file_rel_path, {} + 1) WHERE substr(file_rel_path, 1, {}) = '{deep_prefix}'",
                        deep_prefix.len(),
                        deep_prefix.len(),
                    ),
                )
                .await?;
                execute(
                    tx,
                    &format!(
                        "UPDATE deep_research_passage SET file_rel_path = 'deep_research/' || substr(file_rel_path, {} + 1) WHERE substr(file_rel_path, 1, {}) = '{research_prefix}'",
                        research_prefix.len(),
                        research_prefix.len(),
                    ),
                )
                .await?;
            }
        }
        DbSchemaKind::Session => {
            if table_exists(tx, "output_file").await? {
                let sessions_prefix = crate::project_state::legacy_sessions_prefix();
                execute(
                    tx,
                    &format!(
                        "UPDATE output_file SET path = 'sessions/' || substr(path, {} + 1) WHERE substr(path, 1, {}) = '{sessions_prefix}'",
                        sessions_prefix.len(),
                        sessions_prefix.len(),
                    ),
                )
                .await?;
            }
        }
        DbSchemaKind::Project | DbSchemaKind::User => {
            execute(tx, CREATE_EXTENSION_STATE_SQL).await?;
            execute(tx, CREATE_MCP_SERVERS_SQL).await?;
        }
        DbSchemaKind::Auth => {}
    }
    execute(tx, "PRAGMA user_version = 3").await?;
    Ok(())
}

async fn apply_v3_migration(
    tx: &mut toasty::Transaction<'_>,
    kind: DbSchemaKind,
) -> toasty::Result<()> {
    match kind {
        DbSchemaKind::Session => {
            if table_exists(tx, "child_run").await? {
                if !column_exists(tx, "child_run", "attempt").await? {
                    execute(
                        tx,
                        "ALTER TABLE child_run ADD COLUMN attempt INTEGER NOT NULL DEFAULT 1",
                    )
                    .await?;
                }
                if !column_exists(tx, "child_run", "failure_reason").await? {
                    execute(tx, "ALTER TABLE child_run ADD COLUMN failure_reason TEXT").await?;
                }
                if !column_exists(tx, "child_run", "resumable").await? {
                    execute(
                        tx,
                        "ALTER TABLE child_run ADD COLUMN resumable INTEGER NOT NULL DEFAULT 0",
                    )
                    .await?;
                    execute(
                        tx,
                        "UPDATE child_run SET resumable = 1 WHERE backend = 'lh' AND state IN ('completed', 'failed', 'interrupted')",
                    )
                    .await?;
                }
            }
        }
        DbSchemaKind::DeepResearch => {
            if table_exists(tx, "deep_research_run").await?
                && !column_exists(tx, "deep_research_run", "failure_reason").await?
            {
                execute(
                    tx,
                    "ALTER TABLE deep_research_run ADD COLUMN failure_reason TEXT",
                )
                .await?;
            }
        }
        DbSchemaKind::Project | DbSchemaKind::User | DbSchemaKind::Auth => {}
    }
    execute(tx, "PRAGMA user_version = 4").await?;
    Ok(())
}

async fn migrate_session_v1(tx: &mut toasty::Transaction<'_>) -> toasty::Result<()> {
    rename_table_if_needed(tx, "workflow_run", "dynamic_workflow_run").await?;
    rename_table_if_needed(tx, "workflow_child", "dynamic_workflow_child").await?;
    rebuild_table_with_canonical_values(
        tx,
        "request_usage",
        "kind",
        &[("research", "deep_research"), ("Research", "deep_research")],
    )
    .await?;
    rebuild_table_with_canonical_values(
        tx,
        "session_grant",
        "kind",
        &[
            ("workflow-script", "dynamic-workflow-script"),
            ("workflow-fanout", "dynamic-workflow-fanout"),
        ],
    )
    .await?;
    rebuild_table_with_canonical_values(
        tx,
        "approval_decision",
        "action_kind",
        &[
            ("workflow-script", "dynamic-workflow-script"),
            ("workflow-fanout", "dynamic-workflow-fanout"),
        ],
    )
    .await?;
    if table_exists(tx, "request_usage").await? {
        execute(
            tx,
            "CREATE INDEX IF NOT EXISTS index_request_usage_by_kind ON request_usage(kind)",
        )
        .await?;
    }
    if table_exists(tx, "approval_decision").await? {
        execute(
            tx,
            "CREATE INDEX IF NOT EXISTS index_approval_decision_by_call_entry ON approval_decision(call_entry)",
        )
        .await?;
    }
    if table_exists(tx, "dynamic_workflow_run").await? {
        execute(tx, "DROP INDEX IF EXISTS index_workflow_run_by_state").await?;
        execute(
            tx,
            "CREATE INDEX IF NOT EXISTS index_dynamic_workflow_run_by_state ON dynamic_workflow_run(state)",
        )
        .await?;
    }
    Ok(())
}

async fn migrate_deep_research_v1(tx: &mut toasty::Transaction<'_>) -> toasty::Result<()> {
    for (legacy, current) in [
        ("research_run", "deep_research_run"),
        ("research_outline_section", "deep_research_outline_section"),
        ("research_gap", "deep_research_gap"),
        ("research_source", "deep_research_source"),
        ("research_passage", "deep_research_passage"),
        ("research_step", "deep_research_step"),
        ("research_verification", "deep_research_verification"),
        (
            "research_verification_citation",
            "deep_research_verification_citation",
        ),
    ] {
        rename_table_if_needed(tx, legacy, current).await?;
    }
    if table_exists(tx, "deep_research_passage").await? {
        let deep_prefix = crate::project_state::legacy_deep_research_prefix();
        let research_prefix = crate::project_state::legacy_research_prefix();
        execute(
            tx,
            &format!(
                "UPDATE deep_research_passage SET file_rel_path = '{deep_prefix}' || substr(file_rel_path, {} + 1) WHERE substr(file_rel_path, 1, {}) = '{research_prefix}'",
                research_prefix.len(),
                research_prefix.len(),
            ),
        )
        .await?;
        execute(
            tx,
            "DROP INDEX IF EXISTS index_research_passage_by_canonical_locator",
        )
        .await?;
        execute(
            tx,
            "CREATE INDEX IF NOT EXISTS index_deep_research_passage_by_canonical_locator ON deep_research_passage(canonical_locator)",
        )
        .await?;
    }
    if table_exists(tx, "deep_research_verification").await? {
        execute(
            tx,
            "DROP INDEX IF EXISTS index_research_verification_by_pass_number",
        )
        .await?;
        execute(
            tx,
            "CREATE INDEX IF NOT EXISTS index_deep_research_verification_by_pass_number ON deep_research_verification(pass_number)",
        )
        .await?;
    }
    Ok(())
}

async fn migrate_project_v1(tx: &mut toasty::Transaction<'_>) -> toasty::Result<()> {
    rebuild_table_with_canonical_values(
        tx,
        "project_grant",
        "kind",
        &[
            ("workflow-script", "dynamic-workflow-script"),
            ("workflow-fanout", "dynamic-workflow-fanout"),
        ],
    )
    .await?;
    if table_exists(tx, "extension_trust").await? {
        execute(
            tx,
            "UPDATE extension_trust SET extension_name = 'dynamic-workflow:' || substr(extension_name, length('workflow:') + 1) WHERE substr(extension_name, 1, 9) = 'workflow:' AND NOT EXISTS (SELECT 1 FROM extension_trust canonical WHERE canonical.extension_name = 'dynamic-workflow:' || substr(extension_trust.extension_name, length('workflow:') + 1))",
        )
        .await?;
        execute(
            tx,
            "DELETE FROM extension_trust WHERE substr(extension_name, 1, 9) = 'workflow:'",
        )
        .await?;
    }
    Ok(())
}

async fn migrate_configuration_v1(tx: &mut toasty::Transaction<'_>) -> toasty::Result<()> {
    if table_exists(tx, "configuration").await? {
        execute(
            tx,
            "UPDATE configuration SET key = 'deep_research.' || substr(key, length('research.') + 1) WHERE substr(key, 1, 9) = 'research.' AND NOT EXISTS (SELECT 1 FROM configuration canonical WHERE canonical.key = 'deep_research.' || substr(configuration.key, length('research.') + 1))",
        )
        .await?;
        execute(
            tx,
            "DELETE FROM configuration WHERE substr(key, 1, 9) = 'research.'",
        )
        .await?;
    }
    Ok(())
}

async fn rebuild_table_with_canonical_values(
    tx: &mut toasty::Transaction<'_>,
    table: &str,
    value_column: &str,
    replacements: &[(&str, &str)],
) -> toasty::Result<()> {
    if !table_exists(tx, table).await? {
        return Ok(());
    }
    let statement =
        format!("SELECT sql FROM sqlite_master WHERE type = 'table' AND name = '{table}'");
    let rows = toasty::sql::query(&statement).exec(tx).await?;
    let Some(sql) = rows
        .first()
        .and_then(|row| row.as_record())
        .and_then(|record| record.fields.first())
        .and_then(value_as_string)
    else {
        let message = t!(super::strings::MISSING_MIGRATION_DDL, table = table).to_string();
        return Err(toasty::Error::from_args(format_args!("{message}")));
    };
    if !replacements
        .iter()
        .any(|(legacy, _)| sql.contains(&format!("'{legacy}'")))
    {
        if replacements
            .iter()
            .any(|(_, current)| sql.contains(&format!("'{current}'")))
        {
            return Ok(());
        }
        for (legacy, current) in replacements {
            execute(
                tx,
                &format!(
                    "UPDATE {} SET {} = '{current}' WHERE {} = '{legacy}'",
                    quote_identifier(table),
                    quote_identifier(value_column),
                    quote_identifier(value_column)
                ),
            )
            .await?;
        }
        return Ok(());
    }
    let temporary = format!("lh_v2_migration_{table}");
    let mut temporary_sql = sql.replacen(table, &temporary, 1);
    for (legacy, current) in replacements {
        temporary_sql = temporary_sql.replace(&format!("'{legacy}'"), &format!("'{current}'"));
    }
    execute(tx, &temporary_sql).await?;
    let columns = table_columns(tx, table).await?;
    let quoted_columns = columns
        .iter()
        .map(|column| quote_identifier(column))
        .collect::<Vec<_>>()
        .join(", ");
    let selected_columns = columns
        .iter()
        .map(|column| {
            let quoted = quote_identifier(column);
            if column == value_column {
                let cases = replacements
                    .iter()
                    .map(|(legacy, current)| format!("WHEN {quoted} = '{legacy}' THEN '{current}'"))
                    .collect::<Vec<_>>()
                    .join(" ");
                format!("CASE {cases} ELSE {quoted} END")
            } else {
                quoted
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    execute(
        tx,
        &format!(
            "INSERT INTO {} ({quoted_columns}) SELECT {selected_columns} FROM {}",
            quote_identifier(&temporary),
            quote_identifier(table)
        ),
    )
    .await?;
    execute(tx, &format!("DROP TABLE {}", quote_identifier(table))).await?;
    execute(
        tx,
        &format!(
            "ALTER TABLE {} RENAME TO {}",
            quote_identifier(&temporary),
            quote_identifier(table)
        ),
    )
    .await?;
    Ok(())
}

async fn table_columns(
    tx: &mut toasty::Transaction<'_>,
    table: &str,
) -> toasty::Result<Vec<String>> {
    let statement = format!("PRAGMA table_info({})", quote_identifier(table));
    let rows = toasty::sql::query(&statement).exec(tx).await?;
    Ok(rows
        .iter()
        .filter_map(|row| row.as_record())
        .filter_map(|record| record.fields.get(1))
        .filter_map(value_as_string)
        .collect())
}

fn quote_identifier(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

async fn rename_table_if_needed(
    tx: &mut toasty::Transaction<'_>,
    legacy: &str,
    current: &str,
) -> toasty::Result<()> {
    if table_exists(tx, legacy).await? {
        execute(tx, &format!("ALTER TABLE {legacy} RENAME TO {current}")).await?;
    }
    Ok(())
}

async fn column_exists(
    tx: &mut toasty::Transaction<'_>,
    table: &str,
    column: &str,
) -> toasty::Result<bool> {
    Ok(table_columns(tx, table)
        .await?
        .iter()
        .any(|name| name == column))
}

async fn table_exists(tx: &mut toasty::Transaction<'_>, name: &str) -> toasty::Result<bool> {
    let statement =
        format!("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = '{name}'");
    let rows = toasty::sql::query(&statement).exec(tx).await?;
    let count = rows
        .first()
        .and_then(|row| row.as_record())
        .and_then(|record| record.fields.first())
        .and_then(value_as_i64)
        .unwrap_or(0);
    Ok(count > 0)
}

async fn execute(tx: &mut toasty::Transaction<'_>, statement: &str) -> toasty::Result<()> {
    toasty::sql::query(statement).exec(tx).await?;
    Ok(())
}

fn value_as_string(value: &toasty::stmt::Value) -> Option<String> {
    match value {
        toasty::stmt::Value::String(value) => Some(value.clone()),
        _ => None,
    }
}

fn value_as_i64(value: &toasty::stmt::Value) -> Option<i64> {
    match value {
        toasty::stmt::Value::I8(v) => Some(i64::from(*v)),
        toasty::stmt::Value::I16(v) => Some(i64::from(*v)),
        toasty::stmt::Value::I32(v) => Some(i64::from(*v)),
        toasty::stmt::Value::I64(v) => Some(*v),
        toasty::stmt::Value::U8(v) => Some(i64::from(*v)),
        toasty::stmt::Value::U16(v) => Some(i64::from(*v)),
        toasty::stmt::Value::U32(v) => Some(i64::from(*v)),
        toasty::stmt::Value::U64(v) => i64::try_from(*v).ok(),
        _ => None,
    }
}
