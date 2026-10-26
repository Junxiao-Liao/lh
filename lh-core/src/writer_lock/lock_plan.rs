use std::path::{Path, PathBuf};

use crate::session_store::SessionId;

pub struct WriterLock {
    pub(super) lock_file: PathBuf,
}

impl WriterLock {
    pub fn for_session(sessions_directory: &Path, id: &SessionId) -> Self {
        Self {
            lock_file: sessions_directory.join(format!("{}.db.lock", id.as_str())),
        }
    }
}
