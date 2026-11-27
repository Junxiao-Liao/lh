use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Clone, Default)]
pub struct FullReads {
    revisions: Arc<Mutex<HashMap<PathBuf, String>>>,
}

impl FullReads {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&self, path: &Path, revision: &str) {
        if let Ok(mut revisions) = self.revisions.lock() {
            revisions.insert(path.to_path_buf(), revision.to_owned());
        }
    }

    pub fn revision(&self, path: &Path) -> Option<String> {
        self.revisions
            .lock()
            .ok()
            .and_then(|revisions| revisions.get(path).cloned())
    }

    pub fn forget(&self, path: &Path) {
        if let Ok(mut revisions) = self.revisions.lock() {
            revisions.remove(path);
        }
    }
}
