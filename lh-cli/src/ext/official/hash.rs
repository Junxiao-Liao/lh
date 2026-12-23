use std::{fs, path::Path};

use rust_i18n::t;
use sha2::{Digest, Sha256};

use crate::ext::{
    official_catalog::OfficialExtension,
    strings::{ERROR_NOT_DIRECTORY, ERROR_SYMLINK, ERROR_UNSUPPORTED_FILE_TYPE},
};

pub(super) fn official_content_hash(extension: &OfficialExtension) -> String {
    let mut files = vec![("extension.toml", extension.manifest.as_bytes())];
    if let Some(entry) = extension.entry {
        files.push(("main.lua", entry.as_bytes()));
    }
    hash_files(&mut files)
}

pub(super) fn directory_content_hash(dir: &Path) -> Result<String, String> {
    let root_meta = fs::symlink_metadata(dir).map_err(|error| error.to_string())?;
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return Err(t!(ERROR_NOT_DIRECTORY, path = dir.display().to_string()).to_string());
    }
    let mut files = Vec::new();
    collect_directory_files(dir, dir, &mut files)?;
    let mut refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(rel, bytes)| (rel.as_str(), bytes.as_slice()))
        .collect();
    Ok(hash_files(&mut refs))
}

fn collect_directory_files(
    root: &Path,
    current: &Path,
    files: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), String> {
    let entries = fs::read_dir(current).map_err(|error| error.to_string())?;
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
        if meta.file_type().is_symlink() {
            return Err(t!(ERROR_SYMLINK, path = path.display().to_string()).to_string());
        }
        if meta.is_dir() {
            collect_directory_files(root, &path, files)?;
        } else if meta.is_file() {
            let rel = path.strip_prefix(root).map_err(|error| error.to_string())?;
            let rel_posix = rel
                .components()
                .map(|component| component.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            let bytes = fs::read(&path).map_err(|error| error.to_string())?;
            files.push((rel_posix, bytes));
        } else {
            return Err(t!(
                ERROR_UNSUPPORTED_FILE_TYPE,
                path = path.display().to_string()
            )
            .to_string());
        }
    }
    Ok(())
}

fn hash_files(files: &mut [(&str, &[u8])]) -> String {
    files.sort_by(|a, b| a.0.cmp(b.0));
    let mut hasher = Sha256::new();
    for (rel, bytes) in files {
        hasher.update(rel.as_bytes());
        hasher.update(b"\0");
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(*bytes);
    }
    hex::encode(hasher.finalize())
}
