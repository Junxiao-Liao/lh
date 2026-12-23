use rust_i18n::t;

use super::{
    error::SessionPlanError,
    orm::PlanEntryRow,
    plan_entry::{PlanEntry, validate},
    strings::{OPERATION_READ_ENTRIES, OPERATION_REPLACE_ENTRIES},
    writer::PlanWriter,
};
use crate::store::{SessionDatabase, TimestampMs, begin_write_tx, failure};

#[derive(Clone)]
pub(crate) struct SessionPlan {
    database: SessionDatabase,
}

impl SessionPlan {
    pub(crate) fn new(database: &SessionDatabase) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub(crate) async fn entries(&self) -> Result<Vec<PlanEntry>, SessionPlanError> {
        let mut db = self.database.db();
        let rows = PlanEntryRow::all()
            .order_by(PlanEntryRow::fields().position().asc())
            .exec(&mut db)
            .await
            .map_err(failure::<SessionPlanError>(
                self.database.path(),
                t!(OPERATION_READ_ENTRIES).to_string(),
            ))?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    pub(crate) async fn replace(
        &self,
        entries: Vec<PlanEntry>,
        now: TimestampMs,
    ) -> Result<(), SessionPlanError> {
        validate(&entries)?;
        let path = self.database.path().to_path_buf();
        let operation = t!(OPERATION_REPLACE_ENTRIES).to_string();
        let mut db = self.database.db();
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<SessionPlanError>(&path, operation.clone()))?;
        PlanEntryRow::all()
            .delete()
            .exec(&mut tx)
            .await
            .map_err(failure::<SessionPlanError>(&path, operation.clone()))?;
        for (position, entry) in entries.iter().enumerate() {
            toasty::create!(PlanEntryRow {
                position: position as i64,
                content: entry.content.clone(),
                priority: entry.priority,
                status: entry.status,
                updated_at_ms: now,
            })
            .exec(&mut tx)
            .await
            .map_err(failure::<SessionPlanError>(&path, operation.clone()))?;
        }
        tx.commit()
            .await
            .map_err(failure::<SessionPlanError>(&path, operation))?;
        Ok(())
    }
}

#[async_trait::async_trait]
impl PlanWriter for SessionPlan {
    async fn replace_plan(
        &self,
        entries: Vec<PlanEntry>,
        now: TimestampMs,
    ) -> Result<(), SessionPlanError> {
        self.replace(entries, now).await
    }
}

impl From<PlanEntryRow> for PlanEntry {
    fn from(row: PlanEntryRow) -> Self {
        Self {
            content: row.content,
            priority: row.priority,
            status: row.status,
        }
    }
}
