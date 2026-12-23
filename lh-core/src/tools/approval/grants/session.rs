use std::sync::atomic::{AtomicU64, Ordering};

use rust_i18n::t;

use super::{
    orm::{GrantKindRow, SessionGrantRow},
    types::{GrantColumns, GrantId, GrantRow},
};
use crate::{
    store::{SessionDatabase, TimestampMs, begin_write_tx, failure},
    tools::approval::{
        error::ApprovalError,
        strings::{OPERATION_LIST_GRANTS, OPERATION_RECORD_GRANT, OPERATION_REVOKE_GRANT},
    },
};

static SESSION_GRANTS_GENERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Clone)]
pub struct SessionGrants {
    database: SessionDatabase,
}

impl SessionGrants {
    pub fn new(database: &SessionDatabase) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub(crate) fn generation() -> u64 {
        SESSION_GRANTS_GENERATION.load(Ordering::Acquire)
    }

    pub async fn record(
        &self,
        columns: &GrantColumns,
        now: TimestampMs,
    ) -> Result<GrantRow, ApprovalError> {
        let mut db = self.database.db();
        let row = insert(&mut db, columns, now)
            .await
            .map_err(failure::<ApprovalError>(
                self.database.path(),
                t!(OPERATION_RECORD_GRANT, kind = columns.kind.as_str()).to_string(),
            ))?;
        SESSION_GRANTS_GENERATION.fetch_add(1, Ordering::Release);
        Ok(row)
    }

    pub async fn grants(&self) -> Result<Vec<GrantRow>, ApprovalError> {
        let mut db = self.database.db();
        list(&mut db).await.map_err(failure::<ApprovalError>(
            self.database.path(),
            t!(OPERATION_LIST_GRANTS).to_string(),
        ))
    }

    pub async fn revoke(&self, id: GrantId) -> Result<(), ApprovalError> {
        let mut db = self.database.db();
        revoke(&mut db, id).await.map_err(failure::<ApprovalError>(
            self.database.path(),
            t!(OPERATION_REVOKE_GRANT, id = format!("{id:?}")).to_string(),
        ))?;
        SESSION_GRANTS_GENERATION.fetch_add(1, Ordering::Release);
        Ok(())
    }
}

async fn insert(
    db: &mut toasty::Db,
    columns: &GrantColumns,
    now: TimestampMs,
) -> toasty::Result<GrantRow> {
    let mut tx = begin_write_tx(db).await?;
    let existing = SessionGrantRow::all().exec(&mut tx).await?;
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
            let row = toasty::create!(SessionGrantRow {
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
    let rows = SessionGrantRow::all()
        .order_by(SessionGrantRow::fields().grant_id().asc())
        .exec(db)
        .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

async fn revoke(db: &mut toasty::Db, id: GrantId) -> toasty::Result<()> {
    SessionGrantRow::filter_by_grant_id(id.0)
        .delete()
        .exec(db)
        .await?;
    Ok(())
}

impl From<SessionGrantRow> for GrantRow {
    fn from(row: SessionGrantRow) -> Self {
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
