use rust_i18n::t;

use super::{
    orm::{GrantKindRow, ProjectGrantRow},
    types::{GrantColumns, GrantId, GrantRow},
};
use crate::{
    store::{LazyDatabase, TimestampMs, begin_write_tx, failure},
    tools::approval::{
        error::ProjectGrantError,
        strings::{
            PROJECT_OPERATION_LIST_GRANTS, PROJECT_OPERATION_RECORD_GRANT,
            PROJECT_OPERATION_REVOKE_GRANT,
        },
    },
};

#[derive(Clone)]
pub struct ProjectGrantStore {
    database: LazyDatabase,
}

impl ProjectGrantStore {
    pub(crate) fn new(database: LazyDatabase) -> Self {
        Self { database }
    }

    pub async fn grants(&self) -> Result<Vec<GrantRow>, ProjectGrantError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(ProjectGrantError::Database)?
        else {
            return Ok(Vec::new());
        };
        list(&mut db).await.map_err(failure::<ProjectGrantError>(
            self.database.path(),
            t!(PROJECT_OPERATION_LIST_GRANTS),
        ))
    }

    pub async fn record(
        &self,
        columns: &GrantColumns,
        now: TimestampMs,
    ) -> Result<GrantRow, ProjectGrantError> {
        let mut db = self
            .database
            .writable()
            .await
            .map_err(ProjectGrantError::Database)?;
        insert(&mut db, columns, now)
            .await
            .map_err(failure::<ProjectGrantError>(
                self.database.path(),
                t!(PROJECT_OPERATION_RECORD_GRANT),
            ))
    }

    pub async fn revoke(&self, id: GrantId) -> Result<(), ProjectGrantError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(ProjectGrantError::Database)?
        else {
            return Ok(());
        };
        revoke(&mut db, id)
            .await
            .map_err(failure::<ProjectGrantError>(
                self.database.path(),
                t!(PROJECT_OPERATION_REVOKE_GRANT),
            ))
    }
}

async fn insert(
    db: &mut toasty::Db,
    columns: &GrantColumns,
    now: TimestampMs,
) -> toasty::Result<GrantRow> {
    let mut tx = begin_write_tx(db).await?;
    let existing = ProjectGrantRow::all().exec(&mut tx).await?;
    let mut matched = None;
    for row in existing {
        let grant: GrantRow = row.into();
        if grant.columns == *columns {
            matched = Some(grant);
            break;
        }
    }
    let grant = match matched {
        Some(grant) => grant,
        None => {
            let row = toasty::create!(ProjectGrantRow {
                kind: GrantKindRow::from(columns.kind),
                program: columns.program.clone(),
                argument_prefix: columns.argument_prefix.clone(),
                path_scope: columns.path_scope.clone(),
                host: columns.host.clone(),
                agent: columns.agent.clone(),
                model: columns.model.clone(),
                revision: columns.revision.clone(),
                digest: columns.digest.clone(),
                created_at_ms: now,
            })
            .exec(&mut tx)
            .await?;
            row.into()
        }
    };
    tx.commit().await?;
    Ok(grant)
}

async fn list(db: &mut toasty::Db) -> toasty::Result<Vec<GrantRow>> {
    let rows = ProjectGrantRow::all()
        .order_by(ProjectGrantRow::fields().grant_id().asc())
        .exec(db)
        .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

async fn revoke(db: &mut toasty::Db, id: GrantId) -> toasty::Result<()> {
    ProjectGrantRow::filter_by_grant_id(id.0)
        .delete()
        .exec(db)
        .await?;
    Ok(())
}

impl From<ProjectGrantRow> for GrantRow {
    fn from(row: ProjectGrantRow) -> Self {
        Self {
            id: GrantId(row.grant_id),
            columns: GrantColumns {
                kind: row.kind.into(),
                program: row.program,
                argument_prefix: row.argument_prefix,
                path_scope: row.path_scope,
                host: row.host,
                agent: row.agent,
                model: row.model,
                revision: row.revision,
                digest: row.digest,
            },
            created_at: row.created_at_ms,
        }
    }
}
