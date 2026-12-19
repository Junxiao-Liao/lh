use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use rust_i18n::t;

use super::{
    date::calendar_date,
    entry::{
        EntryDraft, EntryUpdate, MemoryEntry, entry_file_name, validate_draft, validate_entry_path,
        validate_update,
    },
    entry_format,
    error::{ProjectMemoryError, io_failure},
    index::{MemoryIndex, OmittedEntry, render_index},
    locks,
    search::{self, SearchMatch},
    strings::{
        ERROR_SYMLINK, ERROR_TOO_LARGE, OPERATION_CHECK_PATH, OPERATION_READ_ENTRY,
        OPERATION_REBUILD_INDEX, OPERATION_REMOVE_ENTRY, OPERATION_SCAN, OPERATION_WRITE_ENTRY,
    },
};
use crate::{
    project_state::{project_memory_directory, write_atomic},
    store::TimestampMs,
};

const MAX_ENTRY_BYTES: u64 = 1024 * 1024;
const ENTRIES_DIRECTORY: &str = "entries";
const INDEX_FILE: &str = "MEMORY.md";

#[derive(Clone)]
pub struct ProjectMemory {
    memory_root: PathBuf,
}

impl ProjectMemory {
    pub fn new(workspace_root: &Path) -> Self {
        Self {
            memory_root: project_memory_directory(workspace_root),
        }
    }

    pub async fn index(&self) -> Result<MemoryIndex, ProjectMemoryError> {
        let store = self.clone();
        tokio::task::spawn_blocking(move || {
            let (entries, omitted) = store.scan()?;
            Ok(render_index(&entries, &omitted))
        })
        .await
        .map_err(|error| ProjectMemoryError::Io {
            path: self.memory_root.clone(),
            operation: t!(OPERATION_SCAN).to_string(),
            source: std::io::Error::other(error.to_string()),
        })?
    }

    pub async fn has_entries(&self) -> Result<bool, ProjectMemoryError> {
        let store = self.clone();
        tokio::task::spawn_blocking(move || {
            let (entries, _) = store.scan()?;
            Ok(!entries.is_empty())
        })
        .await
        .map_err(|error| ProjectMemoryError::Io {
            path: self.memory_root.clone(),
            operation: t!(OPERATION_SCAN).to_string(),
            source: std::io::Error::other(error.to_string()),
        })?
    }

    pub async fn rebuild(&self) -> Result<(), ProjectMemoryError> {
        let _guard = locks::lock(&self.memory_root).await;
        self.rebuild_locked()
    }

    pub async fn remember(
        &self,
        draft: EntryDraft,
        now: TimestampMs,
    ) -> Result<MemoryEntry, ProjectMemoryError> {
        validate_draft(&draft).map_err(ProjectMemoryError::Draft)?;
        let _guard = locks::lock(&self.memory_root).await;
        self.reject_directory_symlinks()?;
        let entries_directory = self.entries_directory();
        fs::create_dir_all(&entries_directory)
            .map_err(io_failure(&entries_directory, &t!(OPERATION_WRITE_ENTRY)))?;
        let file_name = entry_file_name(&draft.title, &self.entry_names()?);
        let today = calendar_date(now);
        let entry = MemoryEntry {
            path: format!("{ENTRIES_DIRECTORY}/{file_name}"),
            title: draft.title,
            entry_type: draft.entry_type,
            hook: draft.hook,
            created: today.clone(),
            updated: today,
            source: draft.source,
            body: draft.body,
        };
        self.write_entry(&entry)?;
        self.rebuild_locked()
            .map_err(|source| ProjectMemoryError::IndexFailed {
                entry_path: entry.path.clone(),
                source: Box::new(source),
            })?;
        Ok(entry)
    }

    pub async fn update(
        &self,
        path: &str,
        changes: EntryUpdate,
        now: TimestampMs,
    ) -> Result<MemoryEntry, ProjectMemoryError> {
        validate_entry_path(path).map_err(|kind| ProjectMemoryError::InvalidPath {
            path: path.to_owned(),
            kind,
        })?;
        validate_update(&changes).map_err(ProjectMemoryError::Draft)?;
        let _guard = locks::lock(&self.memory_root).await;
        let mut entry = self.load_entry(path)?;
        changes.apply(&mut entry);
        entry.updated = calendar_date(now);
        self.write_entry(&entry)?;
        self.rebuild_locked()
            .map_err(|source| ProjectMemoryError::IndexFailed {
                entry_path: entry.path.clone(),
                source: Box::new(source),
            })?;
        Ok(entry)
    }

    pub async fn forget(&self, path: &str) -> Result<(), ProjectMemoryError> {
        validate_entry_path(path).map_err(|kind| ProjectMemoryError::InvalidPath {
            path: path.to_owned(),
            kind,
        })?;
        let _guard = locks::lock(&self.memory_root).await;
        self.reject_directory_symlinks()?;
        let resolved = self.entry_path(path);
        self.reject_symlink(&resolved, path)?;
        fs::remove_file(&resolved).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                ProjectMemoryError::NotFound {
                    path: path.to_owned(),
                }
            } else {
                io_failure(&resolved, &t!(OPERATION_REMOVE_ENTRY))(error)
            }
        })?;
        self.rebuild_locked()
            .map_err(|source| ProjectMemoryError::IndexFailed {
                entry_path: path.to_owned(),
                source: Box::new(source),
            })?;
        Ok(())
    }

    pub async fn read(&self, path: &str) -> Result<MemoryEntry, ProjectMemoryError> {
        validate_entry_path(path).map_err(|kind| ProjectMemoryError::InvalidPath {
            path: path.to_owned(),
            kind,
        })?;
        self.load_entry(path)
    }

    pub async fn search(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<SearchMatch>, ProjectMemoryError> {
        let (entries, _) = self.scan()?;
        Ok(search::search(&entries, query, limit))
    }

    pub fn entries_directory(&self) -> PathBuf {
        self.memory_root.join(ENTRIES_DIRECTORY)
    }

    pub fn entry_path(&self, relative: &str) -> PathBuf {
        self.memory_root.join(relative)
    }

    fn load_entry(&self, path: &str) -> Result<MemoryEntry, ProjectMemoryError> {
        self.reject_directory_symlinks()?;
        let resolved = self.entry_path(path);
        self.reject_symlink(&resolved, path)?;
        let metadata = fs::metadata(&resolved).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                ProjectMemoryError::NotFound {
                    path: path.to_owned(),
                }
            } else {
                io_failure(&resolved, &t!(OPERATION_READ_ENTRY))(error)
            }
        })?;
        if metadata.len() > MAX_ENTRY_BYTES {
            return Err(ProjectMemoryError::TooLarge {
                path: path.to_owned(),
            });
        }
        let text = fs::read_to_string(&resolved)
            .map_err(io_failure(&resolved, &t!(OPERATION_READ_ENTRY)))?;
        entry_format::parse(path, &text).map_err(|error| ProjectMemoryError::InvalidEntry {
            path: path.to_owned(),
            reason: error.to_string(),
        })
    }

    fn write_entry(&self, entry: &MemoryEntry) -> Result<(), ProjectMemoryError> {
        let resolved = self.entry_path(&entry.path);
        self.reject_symlink(&resolved, &entry.path)?;
        let text = entry_format::render(entry);
        write_atomic(&resolved, text.as_bytes())
            .map_err(io_failure(&resolved, &t!(OPERATION_WRITE_ENTRY)))
    }

    fn rebuild_locked(&self) -> Result<(), ProjectMemoryError> {
        match fs::symlink_metadata(&self.memory_root) {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(source) => {
                return Err(io_failure(&self.memory_root, &t!(OPERATION_REBUILD_INDEX))(
                    source,
                ));
            }
        }
        let (entries, omitted) = self.scan()?;
        let index = render_index(&entries, &omitted);
        let index_path = self.memory_root.join(INDEX_FILE);
        write_atomic(&index_path, index.text.as_bytes())
            .map_err(io_failure(&index_path, &t!(OPERATION_REBUILD_INDEX)))
    }

    fn scan(&self) -> Result<(Vec<MemoryEntry>, Vec<OmittedEntry>), ProjectMemoryError> {
        self.reject_directory_symlinks()?;
        let entries_directory = self.entries_directory();
        let listing = match fs::read_dir(&entries_directory) {
            Ok(listing) => listing,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok((Vec::new(), Vec::new()));
            }
            Err(source) => {
                return Err(io_failure(&entries_directory, &t!(OPERATION_SCAN))(source));
            }
        };
        let mut names = Vec::new();
        for item in listing {
            let item = item.map_err(io_failure(&entries_directory, &t!(OPERATION_SCAN)))?;
            let name = item.file_name().to_string_lossy().into_owned();
            let file_type = item
                .file_type()
                .map_err(io_failure(&entries_directory, &t!(OPERATION_SCAN)))?;
            if name.ends_with(".md") && !file_type.is_dir() {
                names.push(name);
            }
        }
        names.sort();
        let mut entries = Vec::new();
        let mut omitted = Vec::new();
        for name in names {
            let relative = format!("{ENTRIES_DIRECTORY}/{name}");
            let resolved = self.entry_path(&relative);
            let metadata = match fs::symlink_metadata(&resolved) {
                Ok(metadata) => metadata,
                Err(source) => {
                    return Err(io_failure(&resolved, &t!(OPERATION_SCAN))(source));
                }
            };
            let reason = if metadata.file_type().is_symlink() {
                Some(t!(ERROR_SYMLINK, path = relative.as_str()).to_string())
            } else if metadata.len() > MAX_ENTRY_BYTES {
                Some(t!(ERROR_TOO_LARGE, path = relative.as_str()).to_string())
            } else {
                None
            };
            if let Some(reason) = reason {
                omitted.push(OmittedEntry {
                    path: relative,
                    reason,
                });
                continue;
            }
            let text = match fs::read_to_string(&resolved) {
                Ok(text) => text,
                Err(source) => {
                    omitted.push(OmittedEntry {
                        path: relative,
                        reason: source.to_string(),
                    });
                    continue;
                }
            };
            match entry_format::parse(&relative, &text) {
                Ok(entry) => entries.push(entry),
                Err(error) => omitted.push(OmittedEntry {
                    path: relative,
                    reason: error.to_string(),
                }),
            }
        }
        Ok((entries, omitted))
    }

    fn entry_names(&self) -> Result<BTreeSet<String>, ProjectMemoryError> {
        let entries_directory = self.entries_directory();
        let listing = match fs::read_dir(&entries_directory) {
            Ok(listing) => listing,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(BTreeSet::new());
            }
            Err(source) => {
                return Err(io_failure(&entries_directory, &t!(OPERATION_SCAN))(source));
            }
        };
        let mut names = BTreeSet::new();
        for item in listing {
            let item = item.map_err(io_failure(&entries_directory, &t!(OPERATION_SCAN)))?;
            let name = item.file_name().to_string_lossy().into_owned();
            if name.ends_with(".md") {
                names.insert(name);
            }
        }
        Ok(names)
    }

    fn reject_directory_symlinks(&self) -> Result<(), ProjectMemoryError> {
        self.reject_symlink(&self.memory_root, &self.memory_root.display().to_string())?;
        self.reject_symlink(
            &self.entries_directory(),
            &self.entries_directory().display().to_string(),
        )
    }

    fn reject_symlink(&self, path: &Path, display: &str) -> Result<(), ProjectMemoryError> {
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.file_type().is_symlink() => Err(ProjectMemoryError::Symlink {
                path: display.to_owned(),
            }),
            Ok(_) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(source) => Err(io_failure(path, &t!(OPERATION_CHECK_PATH))(source)),
        }
    }
}
