use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use tokio::sync::{mpsc, oneshot};

use super::{
    error::InputAdmissionError,
    input_rows::{admit, claim_pending},
    types::{ClaimedInput, DurableInput},
};
use crate::store::{SessionDatabase, TimestampMs};

pub(super) type Reply<T> = oneshot::Sender<Result<T, InputAdmissionError>>;

pub(super) enum Request {
    Admit(SessionDatabase, String, TimestampMs, Reply<DurableInput>),
    AdmitIfActive(
        SessionDatabase,
        String,
        TimestampMs,
        Reply<Option<DurableInput>>,
    ),
    Claim(SessionDatabase, TimestampMs, Reply<Vec<ClaimedInput>>),
    ClaimOrEndActivity(SessionDatabase, TimestampMs, Reply<Vec<ClaimedInput>>),
}

pub(super) async fn answer_requests(
    active: Arc<AtomicBool>,
    mut received: mpsc::UnboundedReceiver<Request>,
) {
    while let Some(request) = received.recv().await {
        match request {
            Request::Admit(database, payload, now, reply) => {
                answer_unless_abandoned(reply, admit(database, payload, now)).await;
            }
            Request::AdmitIfActive(database, payload, now, reply) => {
                answer_unless_abandoned(reply, async {
                    if !active.load(Ordering::SeqCst) {
                        return Ok(None);
                    }
                    admit(database, payload, now).await.map(Some)
                })
                .await;
            }
            Request::Claim(database, now, reply) => {
                answer_unless_abandoned(reply, Box::pin(claim_pending(database, now))).await;
            }
            Request::ClaimOrEndActivity(database, now, reply) => {
                answer_unless_abandoned(reply, async {
                    let claimed = Box::pin(claim_pending(database, now)).await?;
                    if claimed.is_empty() {
                        active.store(false, Ordering::SeqCst);
                    }
                    Ok(claimed)
                })
                .await;
            }
        }
    }
}

async fn answer_unless_abandoned<T>(
    mut reply: Reply<T>,
    work: impl Future<Output = Result<T, InputAdmissionError>>,
) {
    tokio::select! {
        biased;
        () = reply.closed() => {}
        answer = work => drop(reply.send(answer)),
    }
}
