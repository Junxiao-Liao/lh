use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

static LOCKS: LazyLock<Mutex<HashMap<PathBuf, Arc<AsyncMutex<()>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// One advisory lock per memory root, shared by every session in the process
/// so concurrent writers serialize across sessions the way session ownership
/// serializes across runners.
pub(crate) async fn lock(memory_root: &Path) -> OwnedMutexGuard<()> {
    let lock = {
        let mut locks = match LOCKS.lock() {
            Ok(locks) => locks,
            Err(poisoned) => poisoned.into_inner(),
        };
        locks.retain(|_, lock| Arc::strong_count(lock) > 1);
        Arc::clone(
            locks
                .entry(memory_root.to_path_buf())
                .or_insert_with(|| Arc::new(AsyncMutex::new(()))),
        )
    };
    lock.lock_owned().await
}