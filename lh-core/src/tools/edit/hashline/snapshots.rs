use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use super::tag::tag;
use crate::tools::files::LineCoverage;

const MAX_PATHS: usize = 256;

#[derive(Clone, Debug)]
pub(crate) struct Snapshot {
    pub revision: String,
    pub tag: String,
    pub seen: Option<LineCoverage>,
}

#[derive(Clone, Default)]
pub(crate) struct EditSnapshots {
    inner: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    paths: HashMap<PathBuf, Entry>,
    clock: u64,
}

struct Entry {
    snapshot: Snapshot,
    touched: u64,
}

impl EditSnapshots {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn record_read(&self, path: &Path, revision: &str, lines: &LineCoverage) {
        let known = self
            .head(path)
            .filter(|snapshot| snapshot.revision == revision);
        let seen = match known {
            Some(snapshot) => snapshot.seen.map(|mut seen| {
                seen.add_all(lines);
                seen
            }),
            None => Some(lines.clone()),
        };
        self.record_write(path, revision, seen);
    }

    pub(crate) fn record_write(&self, path: &Path, revision: &str, seen: Option<LineCoverage>) {
        let Ok(mut state) = self.inner.lock() else {
            return;
        };
        state.clock += 1;
        let entry = Entry {
            snapshot: Snapshot {
                revision: revision.to_owned(),
                tag: tag(revision),
                seen,
            },
            touched: state.clock,
        };
        state.paths.insert(path.to_path_buf(), entry);
        forget_oldest(&mut state);
    }

    pub(crate) fn head(&self, path: &Path) -> Option<Snapshot> {
        let Ok(mut state) = self.inner.lock() else {
            return None;
        };
        state.clock += 1;
        let clock = state.clock;
        let entry = state.paths.get_mut(path)?;
        entry.touched = clock;
        Some(entry.snapshot.clone())
    }

    pub(crate) fn invalidate(&self, path: &Path) {
        if let Ok(mut state) = self.inner.lock() {
            state.paths.remove(path);
        }
    }
}

fn forget_oldest(state: &mut State) {
    while state.paths.len() > MAX_PATHS {
        let oldest = state
            .paths
            .iter()
            .min_by_key(|(_, entry)| entry.touched)
            .map(|(path, _)| path.clone());
        let Some(path) = oldest else {
            return;
        };
        state.paths.remove(&path);
    }
}
