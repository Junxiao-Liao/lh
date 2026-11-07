use std::num::NonZeroU16;

use super::super::{
    EntryKind, EntryOrdinal, TimestampMs,
    schema::{DurableInputRow, MessageEntryRow, SessionMetadataRow},
};
use super::types::{AdmissionSeq, ClaimedInput, DurableInput, InputState};

pub(crate) async fn admit(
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

pub(crate) async fn deliver(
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

pub(crate) async fn read(
    db: &mut toasty::Db,
    sequence: AdmissionSeq,
) -> toasty::Result<Option<DurableInput>> {
    let row = DurableInputRow::filter_by_admission_seq(sequence.0)
        .exec(db)
        .await?
        .into_iter()
        .next();
    Ok(row.map(Into::into))
}

pub(crate) async fn pending(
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

pub(crate) async fn claim(
    db: &mut toasty::Db,
    id: &str,
    now: TimestampMs,
) -> toasty::Result<Vec<ClaimedInput>> {
    let mut tx = db.transaction().await?;
    let pending = DurableInputRow::filter(DurableInputRow::fields().delivered_to().is_none())
        .order_by(DurableInputRow::fields().admission_seq().asc())
        .exec(&mut tx)
        .await?;
    let mut claimed = Vec::new();
    for input in pending {
        let metadata = SessionMetadataRow::get_by_session_id(&mut tx, id).await?;
        let entry = toasty::create!(MessageEntryRow {
            parent_ordinal: metadata.active_leaf,
            kind: EntryKind::UserMessage,
            payload: input.payload.clone(),
            created_at_ms: now,
        })
        .exec(&mut tx)
        .await?;
        SessionMetadataRow::filter_by_session_id(id)
            .update()
            .active_leaf(Some(EntryOrdinal(entry.ordinal)))
            .updated_at_ms(now)
            .exec(&mut tx)
            .await?;
        DurableInputRow::filter_by_admission_seq(input.admission_seq)
            .update()
            .delivered_to(Some(EntryOrdinal(entry.ordinal)))
            .delivered_at_ms(Some(now))
            .exec(&mut tx)
            .await?;
        claimed.push(ClaimedInput {
            input: DurableInput {
                sequence: AdmissionSeq(input.admission_seq),
                payload: input.payload,
                admitted_at: input.admitted_at_ms,
                state: InputState::Delivered {
                    entry: EntryOrdinal(entry.ordinal),
                    at: now,
                },
            },
            entry: entry.into(),
        });
    }
    tx.commit().await?;
    Ok(claimed)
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
