use super::super::{TimestampMs, schema::SessionMetadataRow};
use super::types::SessionMetadata;

pub(crate) async fn read(db: &mut toasty::Db, id: &str) -> toasty::Result<SessionMetadata> {
    let row = SessionMetadataRow::get_by_session_id(db, id).await?;
    Ok(row.into())
}

pub(crate) async fn set_title(
    db: &mut toasty::Db,
    id: &str,
    title: &str,
    now: TimestampMs,
) -> toasty::Result<()> {
    SessionMetadataRow::filter_by_session_id(id)
        .update()
        .title(Some(title.to_owned()))
        .updated_at_ms(now)
        .exec(db)
        .await?;
    Ok(())
}

pub(crate) async fn set_active_leaf(
    db: &mut toasty::Db,
    id: &str,
    leaf: Option<super::super::EntryOrdinal>,
    now: TimestampMs,
) -> toasty::Result<()> {
    SessionMetadataRow::filter_by_session_id(id)
        .update()
        .active_leaf(leaf)
        .updated_at_ms(now)
        .exec(db)
        .await?;
    Ok(())
}

impl From<SessionMetadataRow> for SessionMetadata {
    fn from(row: SessionMetadataRow) -> Self {
        Self {
            id: super::types::SessionId::trusted(row.session_id),
            title: row.title,
            active_leaf: row.active_leaf,
            created_at: row.created_at_ms,
            updated_at: row.updated_at_ms,
        }
    }
}
