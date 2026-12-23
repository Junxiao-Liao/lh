use std::path::Path;

use crate::store::{
    DatabaseError,
    connect::{begin_write_tx, failure},
};

use super::{
    CREATE_EXTENSION_STATE_SQL, CREATE_MCP_SERVERS_SQL, DbSchemaKind, SCHEMA_VERSION,
    sql::{
        column_exists, execute, rebuild_table_with_canonical_values, rename_table_if_needed,
        table_exists,
    },
};

pub(super) async fn apply_migrations(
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

