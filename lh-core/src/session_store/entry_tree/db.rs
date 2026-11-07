use std::num::NonZeroU16;

use super::super::{
    TimestampMs,
    metadata::SessionId,
    schema::{MessageEntryRow, SessionMetadataRow},
};
use super::types::{EntryKind, EntryOrdinal, MessageEntry};

pub(crate) async fn append(
    db: &mut toasty::Db,
    id: &SessionId,
    kind: EntryKind,
    payload: &str,
    now: TimestampMs,
) -> toasty::Result<MessageEntry> {
    let mut tx = db.transaction().await?;
    let metadata = SessionMetadataRow::get_by_session_id(&mut tx, id.as_str()).await?;
    let row = toasty::create!(MessageEntryRow {
        parent_ordinal: metadata.active_leaf,
        kind,
        payload,
        created_at_ms: now,
    })
    .exec(&mut tx)
    .await?;
    SessionMetadataRow::filter_by_session_id(id.as_str())
        .update()
        .active_leaf(Some(EntryOrdinal(row.ordinal)))
        .updated_at_ms(now)
        .exec(&mut tx)
        .await?;
    tx.commit().await?;
    Ok(row.into())
}

pub(crate) async fn exists(db: &mut toasty::Db, ordinal: EntryOrdinal) -> toasty::Result<bool> {
    Ok(!MessageEntryRow::filter_by_ordinal(ordinal.0)
        .exec(db)
        .await?
        .is_empty())
}

pub(crate) async fn read(
    db: &mut toasty::Db,
    ordinal: EntryOrdinal,
) -> toasty::Result<Option<MessageEntry>> {
    let row = MessageEntryRow::filter_by_ordinal(ordinal.0)
        .exec(db)
        .await?
        .into_iter()
        .next();
    Ok(row.map(Into::into))
}

pub(crate) async fn page(
    db: &mut toasty::Db,
    after: Option<EntryOrdinal>,
    limit: NonZeroU16,
) -> toasty::Result<Vec<MessageEntry>> {
    let after = after.unwrap_or(EntryOrdinal(0));
    let rows = MessageEntryRow::filter(MessageEntryRow::fields().ordinal().gt(after.0))
        .order_by(MessageEntryRow::fields().ordinal().asc())
        .limit(limit.get() as usize)
        .exec(db)
        .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

impl From<MessageEntryRow> for MessageEntry {
    fn from(row: MessageEntryRow) -> Self {
        Self {
            ordinal: EntryOrdinal(row.ordinal),
            parent: row.parent_ordinal,
            kind: row.kind,
            payload: row.payload,
            created_at: row.created_at_ms,
        }
    }
}
