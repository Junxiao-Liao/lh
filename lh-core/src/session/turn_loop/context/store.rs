use rust_i18n::t;

use super::{
    orm::LiveContextRow,
    reason::ContextReason,
    strings::{OPERATION_READ_OPEN_LIVE_CONTEXT, OPERATION_START_LIVE_CONTEXT},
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

    pub(crate) async fn open_start(&self) -> Result<Option<EntryOrdinal>, DatabaseError> {
        let mut db = self.database.db();
        open_start(&mut db).await.map_err(failure::<DatabaseError>(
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

async fn open_start(db: &mut toasty::Db) -> toasty::Result<Option<EntryOrdinal>> {
    let row = LiveContextRow::filter(LiveContextRow::fields().completed_at_ms().is_none())
        .order_by(LiveContextRow::fields().context_seq().desc())
        .limit(1)
        .exec(db)
        .await?
        .into_iter()
        .next();
    Ok(row.map(|row| row.start_entry))
}
