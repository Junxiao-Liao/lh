use std::{error::Error, fmt, io, path::PathBuf};

use rust_i18n::t;

use super::{
    entry::{DraftError, EntryPathError},
    strings::{
        DRAFT_EMPTY, DRAFT_EMPTY_UPDATE, DRAFT_MULTILINE, ERROR_INDEX_FAILED, ERROR_INVALID_ENTRY,
        ERROR_IO, ERROR_NOT_FOUND, ERROR_SYMLINK, ERROR_TOO_LARGE, PATH_HIDDEN, PATH_MARKDOWN,
        PATH_OUTSIDE, PATH_SEPARATOR, PATH_TRAVERSAL,
    },
};

#[derive(Debug)]
pub enum ProjectMemoryError {
    Io {
        path: PathBuf,
        operation: String,
        source: io::Error,
    },
    InvalidPath {
        path: String,
        kind: EntryPathError,
    },
    Draft(DraftError),
    Symlink {
        path: String,
    },
    NotFound {
        path: String,
    },
    InvalidEntry {
        path: String,
        reason: String,
    },
    TooLarge {
        path: String,
    },
    /// The entry file landed but the index rebuild failed: the write is
    /// partial, and the next rebuild restores the index.
    IndexFailed {
        entry_path: String,
        source: Box<ProjectMemoryError>,
    },
}

impl fmt::Display for ProjectMemoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io {
                path,
                operation,
                source,
            } => write!(
                f,
                "{}",
                t!(
                    ERROR_IO,
                    operation = operation.as_str(),
                    path = path.display().to_string(),
                    source = source.to_string()
                )
            ),
            Self::InvalidPath { path, kind } => {
                let key = match kind {
                    EntryPathError::OutsideEntries => PATH_OUTSIDE,
                    EntryPathError::Traversal => PATH_TRAVERSAL,
                    EntryPathError::Hidden => PATH_HIDDEN,
                    EntryPathError::NotMarkdown => PATH_MARKDOWN,
                    EntryPathError::Separator => PATH_SEPARATOR,
                };
                write!(f, "{}", t!(key, path = path.as_str()))
            }
            Self::Draft(error) => match error {
                DraftError::Empty { field } => {
                    write!(f, "{}", t!(DRAFT_EMPTY, field = field))
                }
                DraftError::MultiLine { field } => {
                    write!(f, "{}", t!(DRAFT_MULTILINE, field = field))
                }
                DraftError::EmptyUpdate => write!(f, "{}", t!(DRAFT_EMPTY_UPDATE)),
            },
            Self::Symlink { path } => write!(f, "{}", t!(ERROR_SYMLINK, path = path.as_str())),
            Self::NotFound { path } => write!(f, "{}", t!(ERROR_NOT_FOUND, path = path.as_str())),
            Self::InvalidEntry { path, reason } => write!(
                f,
                "{}",
                t!(ERROR_INVALID_ENTRY, path = path.as_str(), reason = reason.as_str())
            ),
            Self::TooLarge { path } => write!(f, "{}", t!(ERROR_TOO_LARGE, path = path.as_str())),
            Self::IndexFailed { entry_path, source } => write!(
                f,
                "{}",
                t!(
                    ERROR_INDEX_FAILED,
                    path = entry_path.as_str(),
                    source = source.to_string()
                )
            ),
        }
    }
}

impl Error for ProjectMemoryError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::IndexFailed { source, .. } => Some(source),
            _ => None,
        }
    }
}

pub(super) fn io_failure(
    path: &std::path::Path,
    operation: &str,
) -> impl Fn(io::Error) -> ProjectMemoryError {
    let path = path.to_path_buf();
    let operation = operation.to_owned();
    move |source| ProjectMemoryError::Io {
        path: path.clone(),
        operation: operation.clone(),
        source,
    }
}