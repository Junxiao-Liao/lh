use super::super::{EntryOrdinal, TimestampMs, schema::LiveContextRow};
use super::types::{ContextReason, ContextSeq, LiveContext};

pub(crate) async fn start(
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

pub(crate) async fn complete(
    db: &mut toasty::Db,
    sequence: ContextSeq,
    now: TimestampMs,
) -> toasty::Result<Option<LiveContext>> {
    let mut tx = db.transaction().await?;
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

pub(crate) async fn read(
    db: &mut toasty::Db,
    sequence: ContextSeq,
) -> toasty::Result<Option<LiveContext>> {
    let row = LiveContextRow::filter_by_context_seq(sequence.0)
        .exec(db)
        .await?
        .into_iter()
        .next();
    Ok(row.map(Into::into))
}

pub(crate) async fn open(db: &mut toasty::Db) -> toasty::Result<Option<LiveContext>> {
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
