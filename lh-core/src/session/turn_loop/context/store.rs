use std::collections::BTreeMap;

use rust_i18n::t;

use super::{
    orm::LiveContextRow,
    reason::ContextReason,
    strings::{OPERATION_READ_OPEN_LIVE_CONTEXT, OPERATION_START_LIVE_CONTEXT},
    types::LiveContext,
};
use crate::{
    entry_tree::EntryOrdinal,
    store::{DatabaseError, SessionDatabase, TimestampMs, begin_write_tx, failure},
};

#[derive(Clone)]
pub(crate) struct LiveContexts {
    database: SessionDatabase,
}

impl LiveContexts {
    pub(crate) fn new(database: &SessionDatabase) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub(crate) async fn begin(
        &self,
        entry: EntryOrdinal,
        reason: ContextReason,
        now: TimestampMs,
    ) -> Result<(), DatabaseError> {
        let mut db = self.database.db();
        begin(&mut db, entry, reason, now)
            .await
            .map_err(failure::<DatabaseError>(
                self.database.path(),
                t!(
                    OPERATION_START_LIVE_CONTEXT,
                    reason = format!("{reason:?}"),
                    entry = format!("{entry:?}")
                )
                .to_string(),
            ))
    }

    pub(crate) async fn all(&self) -> Result<Vec<LiveContext>, DatabaseError> {
        let mut db = self.database.db();
        let rows = LiveContextRow::all()
            .order_by(LiveContextRow::fields().context_seq().asc())
            .exec(&mut db)
            .await
            .map_err(failure::<DatabaseError>(
                self.database.path(),
                t!(OPERATION_READ_OPEN_LIVE_CONTEXT).to_string(),
            ))?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    pub(crate) async fn import_contexts(
        &self,
        contexts: &[LiveContext],
        ordinals: &BTreeMap<EntryOrdinal, EntryOrdinal>,
    ) -> Result<(), DatabaseError> {
        let path = self.database.path().to_path_buf();
        let operation = t!(
            OPERATION_START_LIVE_CONTEXT,
            reason = "copy",
            entry = "copy"
        )
        .to_string();
        let mut db = self.database.db();
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<DatabaseError>(&path, operation.clone()))?;
        for context in contexts {
            let Some(start_entry) = ordinals.get(&context.start_entry).copied() else {
                continue;
            };
            toasty::create!(LiveContextRow {
                start_entry,
                reason: context.reason,
                started_at_ms: context.started_at,
                completed_at_ms: context.completed_at,
            })
            .exec(&mut tx)
            .await
            .map_err(failure::<DatabaseError>(&path, operation.clone()))?;
        }
        tx.commit()
            .await
            .map_err(failure::<DatabaseError>(&path, operation))?;
        Ok(())
    }

    pub(crate) async fn open_live_context(&self) -> Result<Option<LiveContext>, DatabaseError> {
        let mut db = self.database.db();
        open(&mut db).await.map_err(failure::<DatabaseError>(
            self.database.path(),
            t!(OPERATION_READ_OPEN_LIVE_CONTEXT).to_string(),
        ))
    }
}

async fn begin(
    db: &mut toasty::Db,
    entry: EntryOrdinal,
    reason: ContextReason,
    now: TimestampMs,
) -> toasty::Result<()> {
    let mut tx = begin_write_tx(db).await?;
    LiveContextRow::filter(LiveContextRow::fields().completed_at_ms().is_none())
        .update()
        .completed_at_ms(Some(now))
        .exec(&mut tx)
        .await?;
    toasty::create!(LiveContextRow {
        start_entry: entry,
        reason,
        started_at_ms: now,
    })
    .exec(&mut tx)
    .await?;
    tx.commit().await
}

async fn open(db: &mut toasty::Db) -> toasty::Result<Option<LiveContext>> {
    let row = LiveContextRow::filter(LiveContextRow::fields().completed_at_ms().is_none())
        .order_by(LiveContextRow::fields().context_seq().desc())
        .limit(1)
        .exec(db)
        .await?
        .into_iter()
        .next();
    Ok(row.map(Into::into))
}

impl From<LiveContextRow> for LiveContext {
    fn from(row: LiveContextRow) -> Self {
        Self {
            start_entry: row.start_entry,
            reason: row.reason,
            started_at: row.started_at_ms,
            completed_at: row.completed_at_ms,
        }
    }
}
