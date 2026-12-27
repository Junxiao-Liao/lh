use std::sync::{Arc, Mutex as StdMutex};

use tokio::sync::oneshot;

pub(crate) fn settle_responder<T>(slot: &Arc<StdMutex<Option<oneshot::Sender<T>>>>, value: T) {
    let responder = slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some(tx) = responder {
        let _ = tx.send(value);
    }
}
