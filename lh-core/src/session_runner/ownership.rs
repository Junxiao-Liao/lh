use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex, MutexGuard},
};

static OWNED: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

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
    }
}

fn registry() -> MutexGuard<'static, HashSet<PathBuf>> {
    match OWNED.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
