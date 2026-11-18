use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

/// Serialization for the harness's file writers: one lock per resolved path,
/// held until the in-flight write settles. It does not promise atomicity
/// against unrelated writers.
#[derive(Clone, Default)]
pub struct PathWriteLocks {
    locks: Arc<Mutex<HashMap<PathBuf, Arc<AsyncMutex<()>>>>>,
}

impl PathWriteLocks {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn lock(&self, path: &Path) -> OwnedMutexGuard<()> {
        let lock = {
            let mut locks = match self.locks.lock() {
                Ok(locks) => locks,
                Err(poisoned) => poisoned.into_inner(),
            };
            locks.retain(|_, lock| Arc::strong_count(lock) > 1);
            Arc::clone(
                locks
                    .entry(path.to_path_buf())
                    .or_insert_with(|| Arc::new(AsyncMutex::new(()))),
            )
        };
        lock.lock_owned().await
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[tokio::test]
    async fn the_same_path_serializes_and_different_paths_do_not() {
        let locks = PathWriteLocks::new();
        let first = locks.lock(Path::new("/w/a")).await;
        let second = tokio::spawn({
            let locks = locks.clone();
            async move {
                let _guard = locks.lock(Path::new("/w/a")).await;
            }
        });
        let other = locks.lock(Path::new("/w/b")).await;
        assert!(!second.is_finished());
        drop(other);
        drop(first);
        second.await.unwrap();
    }
}
