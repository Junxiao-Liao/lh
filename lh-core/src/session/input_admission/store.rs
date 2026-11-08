use std::num::NonZeroU16;

use rust_i18n::t;

use super::{
    error::InputAdmissionError,
    orm::DurableInputRow,
    strings::{
        OPERATION_ADMIT_INPUT, OPERATION_CLAIM_PENDING_INPUTS, OPERATION_DELIVER_INPUT,
        OPERATION_PAGE_PENDING_INPUTS, OPERATION_READ_INPUT,
    },
    types::{AdmissionSeq, ClaimedInput, DurableInput, InputState},
};
use crate::{
    session::entry_tree::{EntryKind, EntryOrdinal, EntryTree, append_in_tx},
    store::{SessionDatabase, TimestampMs, ensure_payload, failure},
};

#[derive(Clone)]
pub struct InputAdmission {
    database: SessionDatabase,
    entry_tree: EntryTree,
}

impl InputAdmission {
    pub fn new(database: &SessionDatabase) -> Self {
        Self {
            database: database.clone(),
            entry_tree: EntryTree::new(database),
        }
    }

    pub async fn admit(
        &mut self,
        payload: &str,
        now: TimestampMs,
    ) -> Result<DurableInput, InputAdmissionError> {
        ensure_payload(payload)?;
        let mut db = self.database.db();
        admit(&mut db, payload, now)
            .await
            .map_err(failure::<InputAdmissionError>(
                self.database.path(),
                t!(OPERATION_ADMIT_INPUT).to_string(),
            ))
    }

    pub async fn deliver(
        &mut self,
        sequence: AdmissionSeq,
        entry: EntryOrdinal,
        now: TimestampMs,
    ) -> Result<DurableInput, InputAdmissionError> {
        if !self.entry_tree.exists(entry).await? {
            return Err(InputAdmissionError::UnknownEntry { ordinal: entry });
        }
        let mut db = self.database.db();
        deliver(&mut db, sequence, entry, now)
            .await
            .map_err(failure::<InputAdmissionError>(
                self.database.path(),
                t!(
                    OPERATION_DELIVER_INPUT,
                    sequence = format!("{sequence:?}"),
                    entry = format!("{entry:?}")
                )
                .to_string(),
            ))?
            .ok_or(InputAdmissionError::InputNotPending { sequence })
    }

    pub async fn input(
        &self,
        sequence: AdmissionSeq,
    ) -> Result<Option<DurableInput>, InputAdmissionError> {
        let mut db = self.database.db();
        read(&mut db, sequence)
            .await
            .map_err(failure::<InputAdmissionError>(
                self.database.path(),
                t!(OPERATION_READ_INPUT, sequence = format!("{sequence:?}")).to_string(),
            ))
    }

    pub async fn pending_inputs_after(
        &self,
        after: Option<AdmissionSeq>,
        limit: NonZeroU16,
    ) -> Result<Vec<DurableInput>, InputAdmissionError> {
        let mut db = self.database.db();
        pending(&mut db, after, limit)
            .await
            .map_err(failure::<InputAdmissionError>(
                self.database.path(),
                t!(OPERATION_PAGE_PENDING_INPUTS, after = format!("{after:?}")).to_string(),
            ))
    }

    pub async fn claim_pending_inputs(
        &mut self,
        now: TimestampMs,
    ) -> Result<Vec<ClaimedInput>, InputAdmissionError> {
        let path = self.database.path().to_path_buf();
        let id = self.database.id().clone();
        let operation = t!(OPERATION_CLAIM_PENDING_INPUTS).to_string();
        let mut tx = self
            .database
            .db_mut()
            .transaction()
            .await
            .map_err(failure::<InputAdmissionError>(&path, operation.clone()))?;
        let pending = DurableInputRow::filter(DurableInputRow::fields().delivered_to().is_none())
            .order_by(DurableInputRow::fields().admission_seq().asc())
            .exec(&mut tx)
            .await
            .map_err(failure::<InputAdmissionError>(&path, operation.clone()))?;
        let mut claimed = Vec::new();
        for input in pending {
            let entry = append_in_tx(&mut tx, &id, EntryKind::UserMessage, &input.payload, now)
                .await
                .map_err(failure::<InputAdmissionError>(&path, operation.clone()))?;
            DurableInputRow::filter_by_admission_seq(input.admission_seq)
                .update()
                .delivered_to(Some(entry.ordinal))
                .delivered_at_ms(Some(now))
                .exec(&mut tx)
                .await
                .map_err(failure::<InputAdmissionError>(&path, operation.clone()))?;
            claimed.push(ClaimedInput {
                input: DurableInput {
                    sequence: AdmissionSeq(input.admission_seq),
                    payload: input.payload,
                    admitted_at: input.admitted_at_ms,
                    state: InputState::Delivered {
                        entry: entry.ordinal,
                        at: now,
                    },
                },
                entry,
            });
        }
        tx.commit()
            .await
            .map_err(failure::<InputAdmissionError>(&path, operation))?;
        Ok(claimed)
    }
}

async fn admit(
    db: &mut toasty::Db,
    payload: &str,
    now: TimestampMs,
) -> toasty::Result<DurableInput> {
    let row = toasty::create!(DurableInputRow {
        payload,
        admitted_at_ms: now,
    })
    .exec(db)
    .await?;
    Ok(row.into())
}

async fn deliver(
    db: &mut toasty::Db,
    sequence: AdmissionSeq,
    entry: EntryOrdinal,
    now: TimestampMs,
) -> toasty::Result<Option<DurableInput>> {
    let mut tx = db.transaction().await?;
    let row = DurableInputRow::filter_by_admission_seq(sequence.0)
        .exec(&mut tx)
        .await?
        .into_iter()
        .next();
    let Some(row) = row else {
        return Ok(None);
    };
    if row.delivered_to.is_some() {
        return Ok(None);
    }
    DurableInputRow::filter_by_admission_seq(sequence.0)
        .update()
        .delivered_to(Some(entry))
        .delivered_at_ms(Some(now))
        .exec(&mut tx)
        .await?;
    tx.commit().await?;
    Ok(Some(DurableInput {
        sequence,
        payload: row.payload,
        admitted_at: row.admitted_at_ms,
        state: InputState::Delivered { entry, at: now },
    }))
}

async fn read(db: &mut toasty::Db, sequence: AdmissionSeq) -> toasty::Result<Option<DurableInput>> {
    let row = DurableInputRow::filter_by_admission_seq(sequence.0)
        .exec(db)
        .await?
        .into_iter()
        .next();
    Ok(row.map(Into::into))
}

async fn pending(
    db: &mut toasty::Db,
    after: Option<AdmissionSeq>,
    limit: NonZeroU16,
) -> toasty::Result<Vec<DurableInput>> {
    let after = after.unwrap_or(AdmissionSeq(0));
    let rows = DurableInputRow::filter(DurableInputRow::fields().delivered_to().is_none())
        .filter(DurableInputRow::fields().admission_seq().gt(after.0))
        .order_by(DurableInputRow::fields().admission_seq().asc())
        .limit(limit.get() as usize)
        .exec(db)
        .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

impl From<DurableInputRow> for DurableInput {
    fn from(row: DurableInputRow) -> Self {
        Self {
            sequence: AdmissionSeq(row.admission_seq),
            payload: row.payload,
            admitted_at: row.admitted_at_ms,
            state: match row.delivered_to {
                None => InputState::Admitted,
                Some(entry) => InputState::Delivered {
                    entry,
                    at: row
                        .delivered_at_ms
                        .unwrap_or(TimestampMs(row.admitted_at_ms.0)),
                },
            },
        }
    }
}
