use std::sync::{Arc, Mutex as StdMutex};

use tokio::sync::oneshot;

pub(crate) fn settle_responder<T>(slot: &Arc<StdMutex<Option<oneshot::Sender<T>>>>, value: T) {
    if let Some(tx) = slot
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take()
    {
        let _ = tx.send(value);
    }
}
