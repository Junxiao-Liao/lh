use std::num::NonZeroU16;

use rust_i18n::t;

use super::{
    error::InputAdmissionError,
    orm::DurableInputRow,
    strings::{OPERATION_ADMIT_INPUT, OPERATION_CLAIM_PENDING_INPUTS},
    types::{AdmissionSeq, ClaimedInput, DurableInput, InputState},
};
use crate::{
    entry_tree::{EntryKind, append_in_tx},
    store::{SessionDatabase, TimestampMs, begin_write_tx, failure},
};

pub(super) async fn admit(
    database: SessionDatabase,
    payload: String,
    now: TimestampMs,
) -> Result<DurableInput, InputAdmissionError> {
    toasty::create!(DurableInputRow {
        payload,
        admitted_at_ms: now,
    })
    .exec(&mut database.db())
    .await
    .map(Into::into)
    .map_err(failure(database.path(), t!(OPERATION_ADMIT_INPUT)))
}

pub(super) async fn claim_pending(
    database: SessionDatabase,
    now: TimestampMs,
) -> Result<Vec<ClaimedInput>, InputAdmissionError> {
    let path = database.path().to_path_buf();
    let id = database.id().clone();
    let operation = t!(OPERATION_CLAIM_PENDING_INPUTS).to_string();
    let mut db = database.db();
    let mut tx = begin_write_tx(&mut db)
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

pub(super) async fn pending(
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
