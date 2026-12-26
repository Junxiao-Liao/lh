use std::{
    fs,
    path::{Path, PathBuf},
};

use rust_i18n::t;

use super::types::InstallError;
use crate::extensions::strings::{
    INSTALL_OP_INSPECT_SOURCE_ENTRY, INSTALL_OP_READ_SOURCE_DIRECTORY,
};

const GIT_DIRECTORY: &str = ".git";

pub(super) struct SourceFile {
    pub(super) relative: PathBuf,
    pub(super) location: PathBuf,
}

#[derive(Default)]
pub(super) struct SourceFiles {
    pub(super) directories: Vec<PathBuf>,
    pub(super) files: Vec<SourceFile>,
    pub(super) left_out_links: Vec<PathBuf>,
}

pub(super) fn list_source_files(root: &Path) -> Result<SourceFiles, InstallError> {
    let root = fs::canonicalize(root).map_err(read_failure(root))?;
    let mut listed = SourceFiles::default();
    list_directory(&root, &mut vec![root.clone()], Path::new(""), &mut listed)?;
    Ok(listed)
}

fn list_directory(
    root: &Path,
    open_directories: &mut Vec<PathBuf>,
    relative_directory: &Path,
    listed: &mut SourceFiles,
) -> Result<(), InstallError> {
    let Some(directory) = open_directories.last().cloned() else {
        return Ok(());
    };
    let mut entries = fs::read_dir(&directory)
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(read_failure(&directory))?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        if entry.file_name() == GIT_DIRECTORY {
            continue;
        }
        let relative = relative_directory.join(entry.file_name());
        let is_link = entry
            .file_type()
            .map_err(inspect_failure(&entry.path()))?
            .is_symlink();
        let Some(location) = (if is_link {
            link_target_inside(root, open_directories, &entry.path())
        } else {
            Some(entry.path())
        }) else {
            listed.left_out_links.push(relative);
            continue;
        };
        let metadata = fs::metadata(&location).map_err(inspect_failure(&location))?;
        if metadata.is_dir() {
            listed.directories.push(relative.clone());
            open_directories.push(location);
            list_directory(root, open_directories, &relative, listed)?;
            open_directories.pop();
        } else if metadata.is_file() {
            listed.files.push(SourceFile { relative, location });
        }
    }
    Ok(())
}

fn link_target_inside(root: &Path, open_directories: &[PathBuf], link: &Path) -> Option<PathBuf> {
    let target = fs::canonicalize(link).ok()?;
    let inside = target.strip_prefix(root).ok()?;
    let is_copied = inside
        .components()
        .all(|component| component.as_os_str() != GIT_DIRECTORY);
    let is_circle = open_directories
        .iter()
        .any(|directory| directory.starts_with(&target));
    (is_copied && !is_circle).then_some(target)
}

fn read_failure(path: &Path) -> impl FnOnce(std::io::Error) -> InstallError {
    let path = path.to_path_buf();
    move |error| InstallError::Io {
        operation: t!(INSTALL_OP_READ_SOURCE_DIRECTORY),
        path,
        detail: error.to_string(),
    }
}

fn inspect_failure(path: &Path) -> impl FnOnce(std::io::Error) -> InstallError {
    let path = path.to_path_buf();
    move |error| InstallError::Io {
        operation: t!(INSTALL_OP_INSPECT_SOURCE_ENTRY),
        path,
        detail: error.to_string(),
    }
}
