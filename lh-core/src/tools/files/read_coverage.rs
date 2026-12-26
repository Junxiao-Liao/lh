use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use super::line_coverage::LineCoverage;

struct ReadLines {
    revision: String,
    total_lines: u64,
    lines: LineCoverage,
}

#[derive(Clone, Default)]
pub(crate) struct ReadCoverage {
    files: Arc<Mutex<HashMap<PathBuf, ReadLines>>>,
}

impl ReadCoverage {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn record_whole(&self, path: &Path, revision: &str) {
        self.record_lines(path, revision, (1, 0), 0);
    }

    pub(crate) fn record_lines(
        &self,
        path: &Path,
        revision: &str,
        (first, last): (u64, u64),
        total_lines: u64,
    ) {
        let Ok(mut files) = self.files.lock() else {
            return;
        };
        let known = files.remove(path).filter(|read| read.revision == revision);
        let mut read = known.unwrap_or_else(|| ReadLines {
            revision: revision.to_owned(),
            total_lines,
            lines: LineCoverage::default(),
        });
        read.lines.add(first, last);
        files.insert(path.to_path_buf(), read);
    }

    pub(crate) fn is_whole(&self, path: &Path, revision: &str) -> bool {
        self.files.lock().is_ok_and(|files| {
            files.get(path).is_some_and(|read| {
                read.revision == revision && read.lines.covers(1, read.total_lines)
            })
        })
    }

    pub(crate) fn forget(&self, path: &Path) {
        if let Ok(mut files) = self.files.lock() {
            files.remove(path);
        }
    }
}
