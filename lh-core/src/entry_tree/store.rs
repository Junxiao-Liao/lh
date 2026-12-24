use std::{collections::BTreeMap, num::NonZeroU16};

use rust_i18n::t;

use super::{
    error::EntryTreeError,
    leaf,
    orm::MessageEntryRow,
    payload::entry_text,
    strings::{
        OPERATION_APPEND_ENTRY, OPERATION_PAGE_ENTRIES, OPERATION_READ_ACTIVE_LEAF,
        OPERATION_READ_ENTRY, OPERATION_SET_ACTIVE_LEAF,
    },
    types::{EntryKind, EntryOrdinal, MessageEntry},
};
use crate::store::{
    SessionDatabase, SessionId, TimestampMs, begin_write_tx, ensure_payload, failure,
};

#[derive(Clone, Debug)]
pub(crate) struct ImportedEntries {
    pub(crate) ordinals: BTreeMap<EntryOrdinal, EntryOrdinal>,
}

#[derive(Clone)]
pub(crate) struct EntryTree {
    database: SessionDatabase,
}

impl EntryTree {
    pub(crate) fn new(database: &SessionDatabase) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub(crate) async fn append(
        &self,
        kind: EntryKind,
        payload: &str,
        now: TimestampMs,
    ) -> Result<MessageEntry, EntryTreeError> {
        ensure_payload(payload)?;
        let path = self.database.path().to_path_buf();
        let id = self.database.id().clone();
        let operation = t!(OPERATION_APPEND_ENTRY, kind = format!("{kind:?}")).to_string();
        let mut db = self.database.db();
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<EntryTreeError>(&path, operation.clone()))?;
        let entry = append_in_tx(&mut tx, &id, kind, payload, now)
            .await
            .map_err(failure::<EntryTreeError>(&path, operation.clone()))?;
        tx.commit()
            .await
            .map_err(failure::<EntryTreeError>(&path, operation))?;
        Ok(entry)
    }

    pub(crate) async fn update_partial(
        &self,
        ordinal: EntryOrdinal,
        payload: &str,
        now: TimestampMs,
    ) -> Result<bool, EntryTreeError> {
        ensure_payload(payload)?;
        let path = self.database.path().to_path_buf();
        let operation = t!(OPERATION_APPEND_ENTRY, kind = "PartialAssistant").to_string();
        let mut db = self.database.db();
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<EntryTreeError>(&path, operation.clone()))?;
        let row = MessageEntryRow::filter_by_ordinal(ordinal.0)
            .exec(&mut tx)
            .await
            .map_err(failure::<EntryTreeError>(&path, operation.clone()))?
            .into_iter()
            .next();
        let Some(row) = row else {
            tx.commit()
                .await
                .map_err(failure::<EntryTreeError>(&path, operation))?;
            return Ok(false);
        };
        if row.kind != EntryKind::PartialAssistant {
            tx.commit()
                .await
                .map_err(failure::<EntryTreeError>(&path, operation))?;
            return Ok(false);
        }
        MessageEntryRow::filter_by_ordinal(ordinal.0)
            .update()
            .payload(payload.to_owned())
            .created_at_ms(now)
            .exec(&mut tx)
            .await
            .map_err(failure::<EntryTreeError>(&path, operation.clone()))?;
        tx.commit()
            .await
            .map_err(failure::<EntryTreeError>(&path, operation))?;
        Ok(true)
    }

    pub(crate) async fn promote_partial(
        &self,
        ordinal: EntryOrdinal,
        kind: EntryKind,
        payload: &str,
        now: TimestampMs,
    ) -> Result<Option<MessageEntry>, EntryTreeError> {
        ensure_payload(payload)?;
        let path = self.database.path().to_path_buf();
        let operation = t!(OPERATION_APPEND_ENTRY, kind = format!("{kind:?}")).to_string();
        let mut db = self.database.db();
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<EntryTreeError>(&path, operation.clone()))?;
        let row = MessageEntryRow::filter_by_ordinal(ordinal.0)
            .exec(&mut tx)
            .await
            .map_err(failure::<EntryTreeError>(&path, operation.clone()))?
            .into_iter()
            .next();
        let Some(row) = row else {
            tx.commit()
                .await
                .map_err(failure::<EntryTreeError>(&path, operation))?;
            return Ok(None);
        };
        if row.kind != EntryKind::PartialAssistant {
            tx.commit()
                .await
                .map_err(failure::<EntryTreeError>(&path, operation))?;
            return Ok(None);
        }
        MessageEntryRow::filter_by_ordinal(ordinal.0)
            .update()
            .kind(kind)
            .payload(payload.to_owned())
            .created_at_ms(now)
            .exec(&mut tx)
            .await
            .map_err(failure::<EntryTreeError>(&path, operation.clone()))?;
        tx.commit()
            .await
            .map_err(failure::<EntryTreeError>(&path, operation))?;
        Ok(Some(MessageEntry {
            ordinal: EntryOrdinal(row.ordinal),
            parent: row.parent_ordinal,
            kind,
            payload: payload.to_owned(),
            created_at: now,
        }))
    }

    pub(crate) async fn discard_partial_leaf(
        &self,
        ordinal: EntryOrdinal,
        now: TimestampMs,
    ) -> Result<bool, EntryTreeError> {
        let path = self.database.path().to_path_buf();
        let id = self.database.id().clone();
        let operation = t!(OPERATION_SET_ACTIVE_LEAF, leaf = format!("{ordinal:?}")).to_string();
        let mut db = self.database.db();
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<EntryTreeError>(&path, operation.clone()))?;
        let active = leaf::parent_in_tx(&mut tx, &id)
            .await
            .map_err(failure::<EntryTreeError>(&path, operation.clone()))?;
        if active != Some(ordinal) {
            tx.commit()
                .await
                .map_err(failure::<EntryTreeError>(&path, operation))?;
            return Ok(false);
        }
        let row = MessageEntryRow::filter_by_ordinal(ordinal.0)
            .exec(&mut tx)
            .await
            .map_err(failure::<EntryTreeError>(&path, operation.clone()))?
            .into_iter()
            .next();
        let Some(row) = row else {
            tx.commit()
                .await
                .map_err(failure::<EntryTreeError>(&path, operation))?;
            return Ok(false);
        };
        if row.kind != EntryKind::PartialAssistant {
            tx.commit()
                .await
                .map_err(failure::<EntryTreeError>(&path, operation))?;
            return Ok(false);
        }
        leaf::set_active_leaf_in_tx(&mut tx, &id, row.parent_ordinal, now)
            .await
            .map_err(failure::<EntryTreeError>(&path, operation.clone()))?;
        MessageEntryRow::filter_by_ordinal(ordinal.0)
            .delete()
            .exec(&mut tx)
            .await
            .map_err(failure::<EntryTreeError>(&path, operation.clone()))?;
        tx.commit()
            .await
            .map_err(failure::<EntryTreeError>(&path, operation))?;
        Ok(true)
    }

    pub(crate) async fn entry(
        &self,
        ordinal: EntryOrdinal,
    ) -> Result<Option<MessageEntry>, EntryTreeError> {
        let mut db = self.database.db();
        read(&mut db, ordinal)
            .await
            .map_err(failure::<EntryTreeError>(
                self.database.path(),
                t!(OPERATION_READ_ENTRY, ordinal = format!("{ordinal:?}")).to_string(),
            ))
    }

    pub(crate) async fn all_entries(&self) -> Result<Vec<MessageEntry>, EntryTreeError> {
        let mut all = Vec::new();
        let mut after = None;
        loop {
            let entries = self.entries_after(after, page_size()).await?;
            let Some(last) = entries.last() else {
                return Ok(all);
            };
            after = Some(last.ordinal);
            all.extend(entries);
        }
    }

    pub(crate) async fn entries_after(
        &self,
        after: Option<EntryOrdinal>,
        limit: NonZeroU16,
    ) -> Result<Vec<MessageEntry>, EntryTreeError> {
        let mut db = self.database.db();
        page(&mut db, after, limit)
            .await
            .map_err(failure::<EntryTreeError>(
                self.database.path(),
                t!(OPERATION_PAGE_ENTRIES, after = format!("{after:?}")).to_string(),
            ))
    }

    pub(crate) async fn entries_in_range(
        &self,
        start: Option<EntryOrdinal>,
        end: EntryOrdinal,
    ) -> Result<Vec<MessageEntry>, EntryTreeError> {
        let mut db = self.database.db();
        range(&mut db, start, end)
            .await
            .map_err(failure::<EntryTreeError>(
                self.database.path(),
                t!(OPERATION_PAGE_ENTRIES, after = format!("{start:?}")).to_string(),
            ))
    }

    pub(crate) async fn branch_entries(
        &self,
        leaf: EntryOrdinal,
        stop_at: Option<EntryOrdinal>,
    ) -> Result<Vec<MessageEntry>, EntryTreeError> {
        let candidates = self.entries_in_range(stop_at, leaf).await?;
        let mut entries = Vec::new();
        let mut cursor = Some(leaf);
        while let Some(ordinal) = cursor {
            let Ok(index) = candidates.binary_search_by_key(&ordinal, |entry| entry.ordinal) else {
                break;
            };
            let Some(entry) = candidates.get(index).cloned() else {
                break;
            };
            let hit_stop = stop_at == Some(ordinal);
            cursor = if hit_stop { None } else { entry.parent };
            entries.push(entry);
        }
        entries.reverse();
        Ok(entries)
    }

    pub(crate) async fn active_leaf(&self) -> Result<Option<EntryOrdinal>, EntryTreeError> {
        let mut db = self.database.db();
        leaf::active_leaf(&mut db, self.database.id())
            .await
            .map_err(failure::<EntryTreeError>(
                self.database.path(),
                t!(OPERATION_READ_ACTIVE_LEAF).to_string(),
            ))
    }

    pub(crate) async fn set_active_leaf(
        &self,
        leaf: Option<EntryOrdinal>,
        now: TimestampMs,
    ) -> Result<(), EntryTreeError> {
        if let Some(ordinal) = leaf {
            self.ensure_entry(ordinal).await?;
        }
        let mut db = self.database.db();
        leaf::set_active_leaf(&mut db, self.database.id(), leaf, now)
            .await
            .map_err(failure::<EntryTreeError>(
                self.database.path(),
                t!(OPERATION_SET_ACTIVE_LEAF, leaf = format!("{leaf:?}")).to_string(),
            ))
    }

    pub(crate) async fn entry_count(&self) -> Result<u64, EntryTreeError> {
        let mut db = self.database.db();
        MessageEntryRow::all()
            .count()
            .exec(&mut db)
            .await
            .map_err(failure::<EntryTreeError>(
                self.database.path(),
                t!(OPERATION_PAGE_ENTRIES, after = "None").to_string(),
            ))
    }

    pub(crate) async fn first_user_text(&self) -> Result<Option<String>, EntryTreeError> {
        let mut after = None;
        loop {
            let entries = self.entries_after(after, page_size()).await?;
            let Some(last_ordinal) = entries.last().map(|entry| entry.ordinal) else {
                return Ok(None);
            };
            if let Some(entry) = entries
                .iter()
                .find(|entry| entry.kind == EntryKind::UserMessage)
            {
                return Ok(Some(entry_text(entry)?));
            }
            after = Some(last_ordinal);
        }
    }

    pub(crate) async fn import_entries(
        &self,
        entries: &[MessageEntry],
        target_leaf: Option<EntryOrdinal>,
        now: TimestampMs,
    ) -> Result<ImportedEntries, EntryTreeError> {
        let path = self.database.path().to_path_buf();
        let operation = t!(OPERATION_APPEND_ENTRY, kind = "copy").to_string();
        let mut db = self.database.db();
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<EntryTreeError>(&path, operation.clone()))?;
        let mut ordinals = BTreeMap::new();
        for entry in entries {
            let parent = match entry.parent {
                Some(parent) => ordinals
                    .get(&parent)
                    .copied()
                    .ok_or(EntryTreeError::InvalidTranscript {
                        ordinal: entry.ordinal,
                    })
                    .map(Some)?,
                None => None,
            };
            let row = toasty::create!(MessageEntryRow {
                parent_ordinal: parent,
                kind: entry.kind,
                payload: entry.payload.clone(),
                created_at_ms: entry.created_at,
            })
            .exec(&mut tx)
            .await
            .map_err(failure::<EntryTreeError>(&path, operation.clone()))?;
            ordinals.insert(entry.ordinal, EntryOrdinal(row.ordinal));
        }
        let active_leaf = target_leaf.and_then(|leaf| ordinals.get(&leaf).copied());
        if let Some(leaf) = active_leaf {
            leaf::move_in_tx(&mut tx, self.database.id(), leaf, now)
                .await
                .map_err(failure::<EntryTreeError>(&path, operation.clone()))?;
        }
        tx.commit()
            .await
            .map_err(failure::<EntryTreeError>(&path, operation))?;
        Ok(ImportedEntries { ordinals })
    }

    pub(crate) async fn exists(&self, ordinal: EntryOrdinal) -> Result<bool, EntryTreeError> {
        let mut db = self.database.db();
        exists(&mut db, ordinal)
            .await
            .map_err(failure::<EntryTreeError>(
                self.database.path(),
                t!(OPERATION_READ_ENTRY, ordinal = format!("{ordinal:?}")).to_string(),
            ))
    }

    async fn ensure_entry(&self, ordinal: EntryOrdinal) -> Result<(), EntryTreeError> {
        if self.exists(ordinal).await? {
            Ok(())
        } else {
            Err(EntryTreeError::UnknownEntry { ordinal })
        }
    }
}

pub(crate) async fn append_in_tx(
    tx: &mut toasty::Transaction<'_>,
    id: &SessionId,
    kind: EntryKind,
    payload: &str,
    now: TimestampMs,
) -> toasty::Result<MessageEntry> {
    let parent = leaf::parent_in_tx(tx, id).await?;
    let row = toasty::create!(MessageEntryRow {
        parent_ordinal: parent,
        kind,
        payload,
        created_at_ms: now,
    })
    .exec(tx)
    .await?;
    leaf::move_in_tx(tx, id, EntryOrdinal(row.ordinal), now).await?;
    Ok(row.into())
}

async fn exists(db: &mut toasty::Db, ordinal: EntryOrdinal) -> toasty::Result<bool> {
    Ok(!MessageEntryRow::filter_by_ordinal(ordinal.0)
        .exec(db)
        .await?
        .is_empty())
}

async fn read(db: &mut toasty::Db, ordinal: EntryOrdinal) -> toasty::Result<Option<MessageEntry>> {
    let row = MessageEntryRow::filter_by_ordinal(ordinal.0)
        .exec(db)
        .await?
        .into_iter()
        .next();
    Ok(row.map(Into::into))
}

async fn page(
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

async fn range(
    db: &mut toasty::Db,
    start: Option<EntryOrdinal>,
    end: EntryOrdinal,
) -> toasty::Result<Vec<MessageEntry>> {
    let lower = start.map_or(0, |ordinal| ordinal.0);
    let rows = MessageEntryRow::filter(
        MessageEntryRow::fields()
            .ordinal()
            .ge(lower)
            .and(MessageEntryRow::fields().ordinal().le(end.0)),
    )
    .order_by(MessageEntryRow::fields().ordinal().asc())
    .exec(db)
    .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

fn page_size() -> NonZeroU16 {
    NonZeroU16::new(200).unwrap_or(NonZeroU16::MIN)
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
