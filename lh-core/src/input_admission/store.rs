use std::{
    num::NonZeroU16,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use rust_i18n::t;
use tokio::sync::{mpsc, oneshot};

use super::{
    admission_owner::{Reply, Request, answer_requests},
    error::InputAdmissionError,
    input_rows::pending,
    strings::{
        OPERATION_ADMIT_INPUT, OPERATION_CLAIM_PENDING_INPUTS, OPERATION_PAGE_PENDING_INPUTS,
    },
    types::{AdmissionSeq, ClaimedInput, DurableInput},
};
use crate::store::{SessionDatabase, TimestampMs, ensure_payload, failure};

#[derive(Clone)]
pub(crate) struct InputAdmission {
    database: SessionDatabase,
    active: Arc<AtomicBool>,
    requests: mpsc::UnboundedSender<Request>,
}

pub(crate) struct InputAdmissionActivity {
    active: Arc<AtomicBool>,
}

impl Drop for InputAdmissionActivity {
    fn drop(&mut self) {
        self.active.store(false, Ordering::SeqCst);
    }
}

impl InputAdmission {
    pub(crate) fn new(database: &SessionDatabase) -> Self {
        let active = Arc::new(AtomicBool::new(false));
        let (requests, received) = mpsc::unbounded_channel();
        tokio::spawn(answer_requests(Arc::clone(&active), received));
        Self {
            database: database.clone(),
            active,
            requests,
        }
    }

    pub(crate) fn activate(&self) -> InputAdmissionActivity {
        self.active.store(true, Ordering::SeqCst);
        InputAdmissionActivity {
            active: Arc::clone(&self.active),
        }
    }

    pub(crate) async fn admit(
        &self,
        payload: &str,
        now: TimestampMs,
    ) -> Result<DurableInput, InputAdmissionError> {
        ensure_payload(payload)?;
        let payload = payload.to_owned();
        self.ask(OPERATION_ADMIT_INPUT, |database, reply| {
            Request::Admit(database, payload, now, reply)
        })
        .await
    }

    pub(crate) async fn admit_if_active(
        &self,
        payload: &str,
        now: TimestampMs,
    ) -> Result<Option<DurableInput>, InputAdmissionError> {
        ensure_payload(payload)?;
        let payload = payload.to_owned();
        self.ask(OPERATION_ADMIT_INPUT, |database, reply| {
            Request::AdmitIfActive(database, payload, now, reply)
        })
        .await
    }

    pub(crate) async fn pending_inputs_after(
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

    pub(crate) async fn claim_pending_inputs(
        &self,
        now: TimestampMs,
    ) -> Result<Vec<ClaimedInput>, InputAdmissionError> {
        self.ask(OPERATION_CLAIM_PENDING_INPUTS, |database, reply| {
            Request::Claim(database, now, reply)
        })
        .await
    }

    pub(crate) async fn claim_pending_inputs_draining(
        &self,
        now: TimestampMs,
    ) -> Result<Vec<ClaimedInput>, InputAdmissionError> {
        self.ask(OPERATION_CLAIM_PENDING_INPUTS, |database, reply| {
            Request::ClaimOrEndActivity(database, now, reply)
        })
        .await
    }

    async fn ask<T>(
        &self,
        operation: &str,
        request: impl FnOnce(SessionDatabase, Reply<T>) -> Request,
    ) -> Result<T, InputAdmissionError> {
        let (reply, answer) = oneshot::channel();
        drop(self.requests.send(request(self.database.clone(), reply)));
        answer.await.unwrap_or_else(|closed| {
            Err(failure(self.database.path(), t!(operation))(
                toasty::Error::connection_lost(closed),
            ))
        })
    }
}
