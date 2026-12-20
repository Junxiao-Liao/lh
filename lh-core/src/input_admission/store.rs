use std::{
    num::NonZeroU16,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use rust_i18n::t;

use super::{
    error::InputAdmissionError,
    orm::DurableInputRow,
    strings::{
        OPERATION_ADMIT_INPUT, OPERATION_CLAIM_PENDING_INPUTS, OPERATION_PAGE_PENDING_INPUTS,
    },
    types::{AdmissionSeq, ClaimedInput, DurableInput, InputState},
};
use tokio::sync::Mutex;

use crate::{
    entry_tree::{EntryKind, append_in_tx},
    store::{SessionDatabase, TimestampMs, ensure_payload, failure},
};

#[derive(Clone)]
pub struct InputAdmission {
    database: SessionDatabase,
    control: Arc<InputAdmissionControl>,
}

struct InputAdmissionControl {
    gate: Mutex<()>,
    active: AtomicBool,
}

pub(crate) struct InputAdmissionActivity {
    control: Arc<InputAdmissionControl>,
}

impl Drop for InputAdmissionActivity {
    fn drop(&mut self) {
        self.control.active.store(false, Ordering::SeqCst);
    }
}

impl InputAdmission {
    pub fn new(database: &SessionDatabase) -> Self {
        Self {
            database: database.clone(),
            control: Arc::new(InputAdmissionControl {
                gate: Mutex::new(()),
                active: AtomicBool::new(false),
            }),
        }
    }

    pub(crate) fn activate(&self) -> InputAdmissionActivity {
        self.control.active.store(true, Ordering::SeqCst);
        InputAdmissionActivity {
            control: Arc::clone(&self.control),
        }
    }

    pub async fn admit(
        &self,
        payload: &str,
        now: TimestampMs,
    ) -> Result<DurableInput, InputAdmissionError> {
        ensure_payload(payload)?;
        let _gate = self.control.gate.lock().await;
        self.admit_unlocked(payload, now).await
    }

    pub async fn admit_if_active(
        &self,
        payload: &str,
        now: TimestampMs,
    ) -> Result<Option<DurableInput>, InputAdmissionError> {
        ensure_payload(payload)?;
        let _gate = self.control.gate.lock().await;
        if !self.control.active.load(Ordering::SeqCst) {
            return Ok(None);
        }
        self.admit_unlocked(payload, now).await.map(Some)
    }

    async fn admit_unlocked(
        &self,
        payload: &str,
        now: TimestampMs,
    ) -> Result<DurableInput, InputAdmissionError> {
        let mut db = self.database.db();
        admit(&mut db, payload, now)
            .await
            .map_err(failure::<InputAdmissionError>(
                self.database.path(),
                t!(OPERATION_ADMIT_INPUT).to_string(),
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
        &self,
        now: TimestampMs,
    ) -> Result<Vec<ClaimedInput>, InputAdmissionError> {
        let _gate = self.control.gate.lock().await;
        self.claim_pending_inputs_unlocked(now).await
    }

    pub(crate) async fn claim_pending_inputs_draining(
        &self,
        now: TimestampMs,
    ) -> Result<Vec<ClaimedInput>, InputAdmissionError> {
        let _gate = self.control.gate.lock().await;
        let claimed = self.claim_pending_inputs_unlocked(now).await?;
        if claimed.is_empty() {
            self.control.active.store(false, Ordering::SeqCst);
        }
        Ok(claimed)
    }

    async fn claim_pending_inputs_unlocked(
        &self,
        now: TimestampMs,
    ) -> Result<Vec<ClaimedInput>, InputAdmissionError> {
        let path = self.database.path().to_path_buf();
        let id = self.database.id().clone();
        let operation = t!(OPERATION_CLAIM_PENDING_INPUTS).to_string();
        let mut db = self.database.db();
        let mut tx = db
            .transaction_builder()
            .mode(toasty_core::driver::operation::TransactionMode::Immediate)
            .begin()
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
