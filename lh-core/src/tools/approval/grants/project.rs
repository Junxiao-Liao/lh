use std::path::{Path, PathBuf};

use rust_i18n::t;

use super::{
    orm::{GrantKindRow, ProjectGrantRow},
    types::{GrantColumns, GrantId, GrantRow},
};
use crate::{
    project_state::project_config_database,
    store::{DatabaseError, TimestampMs, connect, failure},
    tools::approval::{
        error::ProjectGrantError,
        strings::{
            PROJECT_OPERATION_INITIALIZE, PROJECT_OPERATION_LIST_GRANTS,
            PROJECT_OPERATION_RECORD_GRANT, PROJECT_OPERATION_REVOKE_GRANT,
        },
    },
};

pub struct ProjectGrantStore {
    database: PathBuf,
    db: Option<toasty::Db>,
}

impl ProjectGrantStore {
    pub fn new(workspace_root: &Path) -> Self {
        Self {
            database: project_config_database(workspace_root),
            db: None,
        }
    }

    pub fn database(&self) -> &Path {
        &self.database
    }

    pub async fn grants(&mut self) -> Result<Vec<GrantRow>, ProjectGrantError> {
        if !self.database.exists() {
            return Ok(Vec::new());
        }
        let database = self.database.clone();
        let db = self.connect().await?;
        list(db).await.map_err(failure::<ProjectGrantError>(
            &database,
            t!(PROJECT_OPERATION_LIST_GRANTS),
        ))
    }

    pub async fn record(
        &mut self,
        columns: &GrantColumns,
        now: TimestampMs,
    ) -> Result<GrantRow, ProjectGrantError> {
        let database = self.database.clone();
        let db = self.connect().await?;
        insert(db, columns, now)
            .await
            .map_err(failure::<ProjectGrantError>(
                &database,
                t!(PROJECT_OPERATION_RECORD_GRANT),
            ))
    }

    pub async fn revoke(&mut self, id: GrantId) -> Result<(), ProjectGrantError> {
        if !self.database.exists() {
            return Ok(());
        }
        let database = self.database.clone();
        let db = self.connect().await?;
        revoke(db, id).await.map_err(failure::<ProjectGrantError>(
            &database,
            t!(PROJECT_OPERATION_REVOKE_GRANT),
        ))
    }

    async fn connect(&mut self) -> Result<&mut toasty::Db, ProjectGrantError> {
        if self.db.is_none() {
            let database = self.database.clone();
            let mut db = connect(&database, toasty::models!(ProjectGrantRow))
                .await
                .map_err(ProjectGrantError::Database)?;
            if ProjectGrantRow::all().exec(&mut db).await.is_err() {
                db.push_schema()
                    .await
                    .map_err(failure::<ProjectGrantError>(
                        &database,
                        t!(PROJECT_OPERATION_INITIALIZE),
                    ))?;
            }
            self.db = Some(db);
        }
        self.db
            .as_mut()
            .ok_or_else(|| ProjectGrantError::Unavailable {
                path: self.database.clone(),
            })
    }
}

async fn insert(
    db: &mut toasty::Db,
    columns: &GrantColumns,
    now: TimestampMs,
) -> toasty::Result<GrantRow> {
    let mut tx = db.transaction().await?;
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
            },
            created_at: row.created_at_ms,
        }
    }
}

impl From<DatabaseError> for ProjectGrantError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}
