use rust_i18n::t;

use super::{
    error::EntryTreeError,
    leaf,
    orm::MessageEntryRow,
    store::{EntryTree, append_in_tx},
    strings::OPERATION_APPEND_ENTRY,
    types::{EntryKind, EntryOrdinal, MessageEntry},
};
use crate::store::{SessionId, TimestampMs, begin_write_tx, ensure_payload, failure};

impl EntryTree {
    pub(crate) async fn update_draft(
        &self,
        draft: EntryOrdinal,
        payload: &str,
        now: TimestampMs,
    ) -> Result<bool, EntryTreeError> {
        ensure_payload(payload)?;
        let mut db = self.database.db();
        async {
            let mut tx = begin_write_tx(&mut db).await?;
            let is_draft = find_draft_in_tx(&mut tx, draft).await?.is_some();
            if is_draft {
                MessageEntryRow::filter_by_ordinal(draft.0)
                    .update()
                    .payload(payload.to_owned())
                    .created_at_ms(now)
                    .exec(&mut tx)
                    .await?;
            }
            tx.commit().await?;
            Ok(is_draft)
        }
        .await
        .map_err(failure::<EntryTreeError>(
            self.database.path(),
            t!(OPERATION_APPEND_ENTRY, kind = "PartialAssistant").to_string(),
        ))
    }

    pub(crate) async fn replace_draft(
        &self,
        draft: Option<EntryOrdinal>,
        entries: &[(EntryKind, String)],
        now: TimestampMs,
    ) -> Result<Vec<MessageEntry>, EntryTreeError> {
        if draft.is_none() && entries.is_empty() {
            return Ok(Vec::new());
        }
        for (_, payload) in entries {
            ensure_payload(payload)?;
        }
        let id = self.database.id().clone();
        let mut db = self.database.db();
        async {
            let mut tx = begin_write_tx(&mut db).await?;
            if let Some(draft) = draft {
                remove_active_draft_in_tx(&mut tx, &id, draft, now).await?;
            }
            let mut stored = Vec::with_capacity(entries.len());
            for (kind, payload) in entries {
                stored.push(append_in_tx(&mut tx, &id, *kind, payload, now).await?);
            }
            tx.commit().await?;
            Ok(stored)
        }
        .await
        .map_err(failure::<EntryTreeError>(
            self.database.path(),
            t!(OPERATION_APPEND_ENTRY, kind = "AssistantMessage").to_string(),
        ))
    }
}

async fn find_draft_in_tx(
    tx: &mut toasty::Transaction<'_>,
    draft: EntryOrdinal,
) -> toasty::Result<Option<MessageEntryRow>> {
    let rows = MessageEntryRow::filter_by_ordinal(draft.0).exec(tx).await?;
    Ok(rows
        .into_iter()
        .find(|row| row.kind == EntryKind::PartialAssistant))
}

async fn remove_active_draft_in_tx(
    tx: &mut toasty::Transaction<'_>,
    id: &SessionId,
    draft: EntryOrdinal,
    now: TimestampMs,
) -> toasty::Result<()> {
    if leaf::parent_in_tx(tx, id).await? != Some(draft) {
        return Ok(());
    }
    if let Some(row) = find_draft_in_tx(tx, draft).await? {
        leaf::set_active_leaf_in_tx(tx, id, row.parent_ordinal, now).await?;
        MessageEntryRow::filter_by_ordinal(draft.0)
            .delete()
            .exec(tx)
            .await?;
    }
    Ok(())
}
