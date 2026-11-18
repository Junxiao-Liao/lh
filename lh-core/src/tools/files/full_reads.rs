use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

/// The session's record of whole-file reads: the revision each path was last
/// served at in full. A whole-file replacement is authorized only against a
/// full read at the current revision.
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn a_recorded_full_read_reports_its_revision_until_replaced() {
        let reads = FullReads::new();
        assert_eq!(reads.revision(Path::new("/w/a")), None);
        reads.record(Path::new("/w/a"), "r1");
        assert_eq!(reads.revision(Path::new("/w/a")).as_deref(), Some("r1"));
        reads.record(Path::new("/w/a"), "r2");
        assert_eq!(reads.revision(Path::new("/w/a")).as_deref(), Some("r2"));
        assert_eq!(reads.revision(Path::new("/w/b")), None);
    }
}
