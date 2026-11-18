use std::{fs, io, path::Path};

use rand::RngCore;

/// Atomic replacement: a temp file in the target directory, the existing file
/// mode preserved, then rename. Readers see the old or the new file, never a
/// partial write.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    if let Some(parent) = parent {
        fs::create_dir_all(parent)?;
    }
    let existing_mode = fs::metadata(path)
        .ok()
        .map(|metadata| metadata.permissions());
    let mut suffix_bytes = [0u8; 8];
    rand::thread_rng().fill_bytes(&mut suffix_bytes);
    let suffix = u64::from_le_bytes(suffix_bytes);
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_owned());
    let temp = path.with_file_name(format!(".{file_name}.lh-tmp-{suffix:016x}"));
    let result = (|| {
        fs::write(&temp, bytes)?;
        if let Some(permissions) = existing_mode {
            fs::set_permissions(&temp, permissions)?;
        }
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn scratch_directory(name: &str) -> std::path::PathBuf {
        let mut bytes = [0u8; 8];
        rand::thread_rng().fill_bytes(&mut bytes);
        let suffix: u64 = u64::from_le_bytes(bytes);
        let path = std::env::temp_dir().join(format!("lh-files-{name}-{suffix:016x}"));
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn a_write_creates_parents_and_replaces_content() {
        let directory = scratch_directory("write");
        let path = directory.join("nested/file.txt");
        write_atomic(&path, b"one").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"one");
        write_atomic(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        let leftovers: Vec<_> = fs::read_dir(directory.join("nested"))
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().contains("lh-tmp"))
            .collect();
        assert!(leftovers.is_empty());
        fs::remove_dir_all(&directory).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn an_existing_file_mode_survives_replacement() {
        use std::os::unix::fs::PermissionsExt;

        let directory = scratch_directory("mode");
        let path = directory.join("script.sh");
        fs::write(&path, b"old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        write_atomic(&path, b"new").unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
        fs::remove_dir_all(&directory).unwrap();
    }
}
