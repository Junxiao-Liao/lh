use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use super::tag::tag;

const MAX_PATHS: usize = 256;
const MAX_TEXT_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug)]
pub(crate) struct Snapshot {
    pub text: String,
    pub tag: String,
    pub seen: Option<BTreeSet<u64>>,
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

    pub(crate) fn record_read(&self, path: &Path, text: &str, seen: BTreeSet<u64>) -> String {
        let value = tag(text);
        self.store(path, text, &value, Some(seen));
        value
    }

    pub(crate) fn record_write(
        &self,
        path: &Path,
        text: &str,
        seen: Option<BTreeSet<u64>>,
    ) -> String {
        let value = tag(text);
        self.store(path, text, &value, seen);
        value
    }

    pub(crate) fn record_seen(&self, path: &Path, expected_tag: &str, lines: &[u64]) {
        let Ok(mut state) = self.inner.lock() else {
            return;
        };
        if let Some(entry) = state.paths.get_mut(path)
            && entry.snapshot.tag == expected_tag
            && let Some(seen) = entry.snapshot.seen.as_mut()
        {
            seen.extend(lines.iter().copied());
        }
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

    fn store(&self, path: &Path, text: &str, value: &str, seen: Option<BTreeSet<u64>>) {
        let Ok(mut state) = self.inner.lock() else {
            return;
        };
        state.clock += 1;
        let touched = state.clock;
        let snapshot = Snapshot {
            text: text.to_owned(),
            tag: value.to_owned(),
            seen,
        };
        state
            .paths
            .insert(path.to_path_buf(), Entry { snapshot, touched });
        evict(&mut state);
    }
}

fn evict(state: &mut State) {
    let bytes: usize = state
        .paths
        .values()
        .map(|entry| entry.snapshot.text.len())
        .sum();
    if state.paths.len() <= MAX_PATHS && bytes <= MAX_TEXT_BYTES {
        return;
    }
    while state.paths.len() > MAX_PATHS
        || state
            .paths
            .values()
            .map(|entry| entry.snapshot.text.len())
            .sum::<usize>()
            > MAX_TEXT_BYTES
    {
        let oldest = state
            .paths
            .iter()
            .min_by_key(|(_, entry)| entry.touched)
            .map(|(path, _)| path.clone());
        match oldest {
            Some(path) => {
                state.paths.remove(&path);
            }
            None => break,
        }
    }
}
