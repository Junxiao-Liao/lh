use std::{fs, path::Path};

use sha2::{Digest, Sha256};

use crate::ext::official_catalog::OfficialExtension;

const MANIFEST_FILE: &str = "extension.toml";
const ENTRY_FILE: &str = "main.lua";
pub(super) const SHIPPED_FILES: [&str; 2] = [MANIFEST_FILE, ENTRY_FILE];

pub(super) fn shipped_files(
    extension: &OfficialExtension,
) -> impl Iterator<Item = (&'static str, &'static [u8])> {
    [
        Some((MANIFEST_FILE, extension.manifest.as_bytes())),
        extension.entry.map(|entry| (ENTRY_FILE, entry.as_bytes())),
    ]
    .into_iter()
    .flatten()
}

pub(super) fn official_content_hash(extension: &OfficialExtension) -> String {
    hash_files(shipped_files(extension))
}

pub(super) fn installed_content_hash(directory: &Path) -> Option<String> {
    if !fs::symlink_metadata(directory).ok()?.is_dir() {
        return None;
    }
    let mut installed = Vec::new();
    for name in SHIPPED_FILES {
        let path = directory.join(name);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() => installed.push((name, fs::read(path).ok()?)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            _ => return None,
        }
    }
    Some(hash_files(
        installed
            .iter()
            .map(|(name, content)| (*name, content.as_slice())),
    ))
}

fn hash_files<'a>(files: impl Iterator<Item = (&'a str, &'a [u8])>) -> String {
    let hasher = files.fold(Sha256::new(), |hasher, (name, content)| {
        hasher
            .chain_update(name.as_bytes())
            .chain_update(b"\0")
            .chain_update((content.len() as u64).to_le_bytes())
            .chain_update(content)
    });
    hex::encode(hasher.finalize())
}
