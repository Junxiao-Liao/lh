//! The write boundary: the only module that creates files and directories.

use std::fs;
use std::io;
use std::io::Write;
use std::path::Path;

use super::state_error::StateError;
use super::state_tree_plan::{IgnoreFile, StatePlan};

pub(crate) fn create(plan: &StatePlan) -> Result<(), StateError> {
    require_directory(&plan.workspace_root)?;
    plan.directories
        .iter()
        .try_for_each(|directory| ensure_directory(directory))?;
    plan.ignore_files.iter().try_for_each(write_if_missing)
}

fn require_directory(path: &Path) -> Result<(), StateError> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => Err(StateError::NotADirectory {
            path: path.to_path_buf(),
        }),
        Err(source) => Err(StateError::InspectPath {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn ensure_directory(path: &Path) -> Result<(), StateError> {
    match fs::create_dir_all(path) {
        Ok(()) => Ok(()),
        Err(_) if path.is_file() => Err(StateError::NotADirectory {
            path: path.to_path_buf(),
        }),
        Err(source) => Err(StateError::CreateDirectory {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn write_if_missing(file: &IgnoreFile) -> Result<(), StateError> {
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&file.path)
    {
        Ok(mut handle) => handle
            .write_all(file.contents.as_bytes())
            .map_err(|source| StateError::WriteIgnoreFile {
                path: file.path.clone(),
                source,
            }),
        Err(source) if source.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(source) => Err(StateError::WriteIgnoreFile {
            path: file.path.clone(),
            source,
        }),
    }
}
