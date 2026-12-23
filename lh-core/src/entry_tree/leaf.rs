use super::orm::BranchRow;
use super::types::EntryOrdinal;
use crate::store::{SessionId, TimestampMs};

pub(crate) async fn create_in_tx(
    tx: &mut toasty::Transaction<'_>,
    id: &SessionId,
    now: TimestampMs,
) -> toasty::Result<()> {
    toasty::create!(BranchRow {
        session_id: id.as_str(),
        active_leaf: None,
        updated_at_ms: now,
    })
    .exec(tx)
    .await?;
    Ok(())
}

pub(super) async fn active_leaf(
    db: &mut toasty::Db,
    id: &SessionId,
) -> toasty::Result<Option<EntryOrdinal>> {
    let row = BranchRow::get_by_session_id(db, id.as_str()).await?;
    Ok(row.active_leaf)
}

pub(super) async fn set_active_leaf(
    db: &mut toasty::Db,
    id: &SessionId,
    leaf: Option<EntryOrdinal>,
    now: TimestampMs,
) -> toasty::Result<()> {
    BranchRow::filter_by_session_id(id.as_str())
        .update()
        .active_leaf(leaf)
        .updated_at_ms(now)
        .exec(db)
        .await?;
    Ok(())
}

pub(super) async fn set_active_leaf_in_tx(
    tx: &mut toasty::Transaction<'_>,
    id: &SessionId,
    leaf: Option<EntryOrdinal>,
    now: TimestampMs,
) -> toasty::Result<()> {
    BranchRow::filter_by_session_id(id.as_str())
        .update()
        .active_leaf(leaf)
        .updated_at_ms(now)
        .exec(tx)
        .await?;
    Ok(())
}

pub(super) async fn parent_in_tx(
    tx: &mut toasty::Transaction<'_>,
    id: &SessionId,
) -> toasty::Result<Option<EntryOrdinal>> {
    let row = BranchRow::get_by_session_id(tx, id.as_str()).await?;
    Ok(row.active_leaf)
}

pub(super) async fn move_in_tx(
    tx: &mut toasty::Transaction<'_>,
    id: &SessionId,
    leaf: EntryOrdinal,
    now: TimestampMs,
) -> toasty::Result<()> {
    BranchRow::filter_by_session_id(id.as_str())
        .update()
        .active_leaf(Some(leaf))
        .updated_at_ms(now)
        .exec(tx)
        .await?;
    Ok(())
}
