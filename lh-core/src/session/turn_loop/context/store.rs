use std::collections::BTreeMap;

use rust_i18n::t;

use super::{
    error::LiveContextError,
    orm::LiveContextRow,
    reason::ContextReason,
    sequence::ContextSeq,
    strings::{
        OPERATION_COMPLETE_LIVE_CONTEXT, OPERATION_READ_OPEN_LIVE_CONTEXT,
        OPERATION_START_LIVE_CONTEXT,
    },
    types::LiveContext,
};
use crate::{
    entry_tree::{EntryOrdinal, EntryTree},
    store::{SessionDatabase, TimestampMs, failure},
};

#[derive(Clone)]
pub struct LiveContexts {
    database: SessionDatabase,
    entry_tree: EntryTree,
}

impl LiveContexts {
    pub fn new(database: &SessionDatabase) -> Self {
        Self {
            database: database.clone(),
            entry_tree: EntryTree::new(database),
        }
    }

    pub async fn start(
        &self,
        entry: EntryOrdinal,
        reason: ContextReason,
        now: TimestampMs,
    ) -> Result<LiveContext, LiveContextError> {
        if !self
            .entry_tree
            .exists(entry)
            .await
            .map_err(LiveContextError::EntryTree)?
        {
            return Err(LiveContextError::UnknownEntry { ordinal: entry });
        }
        let mut db = self.database.db();
        start(&mut db, entry, reason, now)
            .await
            .map_err(failure::<LiveContextError>(
                self.database.path(),
                t!(
                    OPERATION_START_LIVE_CONTEXT,
                    reason = format!("{reason:?}"),
                    entry = format!("{entry:?}")
                )
                .to_string(),
            ))
    }

    pub async fn complete(
        &self,
        sequence: ContextSeq,
        now: TimestampMs,
    ) -> Result<LiveContext, LiveContextError> {
        let mut db = self.database.db();
        complete(&mut db, sequence, now)
            .await
            .map_err(failure::<LiveContextError>(
                self.database.path(),
                t!(
                    OPERATION_COMPLETE_LIVE_CONTEXT,
                    sequence = format!("{sequence:?}")
                )
                .to_string(),
            ))?
            .ok_or(LiveContextError::ContextNotOpen { sequence })
    }

    pub(crate) async fn all(&self) -> Result<Vec<LiveContext>, LiveContextError> {
        let mut db = self.database.db();
        let rows = LiveContextRow::all()
            .order_by(LiveContextRow::fields().context_seq().asc())
            .exec(&mut db)
            .await
            .map_err(failure::<LiveContextError>(
                self.database.path(),
                t!(OPERATION_READ_OPEN_LIVE_CONTEXT).to_string(),
            ))?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    pub(crate) async fn import_contexts(
        &self,
        contexts: &[LiveContext],
        ordinals: &BTreeMap<EntryOrdinal, EntryOrdinal>,
    ) -> Result<(), LiveContextError> {
        let path = self.database.path().to_path_buf();
        let operation = t!(
            OPERATION_START_LIVE_CONTEXT,
            reason = "copy",
            entry = "copy"
        )
        .to_string();
        let mut db = self.database.db();
        let mut tx = db
            .transaction()
            .await
            .map_err(failure::<LiveContextError>(&path, operation.clone()))?;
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
            .map_err(failure::<LiveContextError>(&path, operation.clone()))?;
        }
        tx.commit()
            .await
            .map_err(failure::<LiveContextError>(&path, operation))?;
        Ok(())
    }

    pub async fn open_live_context(&self) -> Result<Option<LiveContext>, LiveContextError> {
        let mut db = self.database.db();
        open(&mut db).await.map_err(failure::<LiveContextError>(
            self.database.path(),
            t!(OPERATION_READ_OPEN_LIVE_CONTEXT).to_string(),
        ))
    }
}

async fn start(
    db: &mut toasty::Db,
    entry: EntryOrdinal,
    reason: ContextReason,
    now: TimestampMs,
) -> toasty::Result<LiveContext> {
    let row = toasty::create!(LiveContextRow {
        start_entry: entry,
        reason,
        started_at_ms: now,
    })
    .exec(db)
    .await?;
    Ok(row.into())
}

async fn complete(
    db: &mut toasty::Db,
    sequence: ContextSeq,
    now: TimestampMs,
) -> toasty::Result<Option<LiveContext>> {
    let mut tx = db
        .transaction_builder()
        .mode(toasty_core::driver::operation::TransactionMode::Immediate)
        .begin()
        .await?;
    let row = LiveContextRow::filter_by_context_seq(sequence.0)
        .exec(&mut tx)
        .await?
        .into_iter()
        .next();
    let Some(row) = row else {
        return Ok(None);
    };
    if row.completed_at_ms.is_some() {
        return Ok(None);
    }
    LiveContextRow::filter_by_context_seq(sequence.0)
        .update()
        .completed_at_ms(Some(now))
        .exec(&mut tx)
        .await?;
    tx.commit().await?;
    Ok(Some(LiveContext {
        sequence,
        start_entry: row.start_entry,
        reason: row.reason,
        started_at: row.started_at_ms,
        completed_at: Some(now),
    }))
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
            sequence: ContextSeq(row.context_seq),
            start_entry: row.start_entry,
            reason: row.reason,
            started_at: row.started_at_ms,
            completed_at: row.completed_at_ms,
        }
    }
}
