use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use super::tag::tag;

const MAX_PATHS: usize = 256;
const MAX_TEXT_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub text: String,
    pub tag: String,
    /// The lines a read displayed; `None` means unrestricted (a write created
    /// the snapshot, so the model authored the whole content).
    pub seen: Option<BTreeSet<u64>>,
}

/// The session's hashline snapshots: one head version per path, bounded by
/// path count and retained bytes, oldest-touched evicted first.
#[derive(Clone, Default)]
pub struct EditSnapshots {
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
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_read(&self, path: &Path, text: &str, seen: BTreeSet<u64>) -> String {
        let value = tag(text);
        self.store(path, text, &value, Some(seen));
        value
    }

    pub fn record_write(&self, path: &Path, text: &str, seen: Option<BTreeSet<u64>>) -> String {
        let value = tag(text);
        self.store(path, text, &value, seen);
        value
    }

    pub fn record_seen(&self, path: &Path, expected_tag: &str, lines: &[u64]) {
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

    pub fn head(&self, path: &Path) -> Option<Snapshot> {
        let Ok(mut state) = self.inner.lock() else {
            return None;
        };
        state.clock += 1;
        let clock = state.clock;
        let entry = state.paths.get_mut(path)?;
        entry.touched = clock;
        Some(entry.snapshot.clone())
    }

    pub fn invalidate(&self, path: &Path) {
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn a_read_snapshot_carries_its_seen_lines_and_a_write_replaces_it() {
        let snapshots = EditSnapshots::new();
        let path = Path::new("/w/a");
        let value = snapshots.record_read(path, "one\ntwo\n", BTreeSet::from([1]));
        let head = snapshots.head(path).unwrap();
        assert_eq!(head.tag, value);
        assert_eq!(head.seen, Some(BTreeSet::from([1])));
        snapshots.record_seen(path, &value, &[2]);
        assert_eq!(
            snapshots.head(path).unwrap().seen,
            Some(BTreeSet::from([1, 2]))
        );
        snapshots.record_seen(path, "0000", &[3]);
        assert_eq!(
            snapshots.head(path).unwrap().seen,
            Some(BTreeSet::from([1, 2]))
        );
        let written = snapshots.record_write(path, "one\ntwo\nthree\n", None);
        let head = snapshots.head(path).unwrap();
        assert_eq!(head.tag, written);
        assert_eq!(head.seen, None);
        snapshots.invalidate(path);
        assert!(snapshots.head(path).is_none());
    }
}
