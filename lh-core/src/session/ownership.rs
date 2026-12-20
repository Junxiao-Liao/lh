use tokio::sync::Notify;

use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex, MutexGuard},
};

static OWNED: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
static RELEASE_NOTIFY: LazyLock<Notify> = LazyLock::new(Notify::new);

pub struct SessionOwnership {
    database: PathBuf,
}

impl SessionOwnership {
    pub fn acquire(database: PathBuf) -> Result<Arc<Self>, PathBuf> {
        let mut owned = registry();
        if !owned.insert(database.clone()) {
            return Err(database);
        }
        Ok(Arc::new(Self { database }))
    }
}

impl Drop for SessionOwnership {
    fn drop(&mut self) {
        registry().remove(&self.database);
        RELEASE_NOTIFY.notify_waiters();
    }
}

pub(crate) async fn wait_released(database: PathBuf) {
    loop {
        let notified = RELEASE_NOTIFY.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if !registry().contains(&database) {
            return;
        }
        notified.await;
    }
}

fn registry() -> MutexGuard<'static, HashSet<PathBuf>> {
    match OWNED.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
