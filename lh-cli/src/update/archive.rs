use super::{plan::ArchiveFormat, types::UpdateError};

pub fn extract_binary(
    archive_bytes: &[u8],
    format: ArchiveFormat,
    binary_name: &str,
) -> Result<Vec<u8>, UpdateError> {
    match format {
        ArchiveFormat::TarGz => extract_tar_gz(archive_bytes, binary_name),
        ArchiveFormat::Zip => extract_zip(archive_bytes, binary_name),
    }
}

#[cfg(unix)]
fn extract_tar_gz(archive_bytes: &[u8], binary_name: &str) -> Result<Vec<u8>, UpdateError> {
    use std::io::Read;

    let decoder = flate2::read::GzDecoder::new(archive_bytes);
    let mut archive = tar::Archive::new(decoder);
    let entries = archive
        .entries()
        .map_err(|error| UpdateError::Archive(error.to_string()))?;
    for entry in entries {
        let mut entry = entry.map_err(|error| UpdateError::Archive(error.to_string()))?;
        let path = entry
            .path()
            .map_err(|error| UpdateError::Archive(error.to_string()))?;
        let normalized = path
            .to_str()
            .map(|value| value.trim_start_matches("./"))
            .unwrap_or("");
        if normalized == binary_name {
            if !entry.header().entry_type().is_file() {
                return Err(UpdateError::Archive(format!(
                    "archive entry {binary_name} is not a regular file"
                )));
            }
            let mut bytes = Vec::new();
            entry
                .read_to_end(&mut bytes)
                .map_err(|error| UpdateError::Archive(error.to_string()))?;
            if bytes.is_empty() {
                return Err(UpdateError::Archive(format!(
                    "archive entry {binary_name} is empty"
                )));
            }
            return Ok(bytes);
        }
    }
    Err(UpdateError::Archive(format!(
        "archive did not contain {binary_name}"
    )))
}

#[cfg(not(unix))]
fn extract_tar_gz(_archive_bytes: &[u8], _binary_name: &str) -> Result<Vec<u8>, UpdateError> {
    Err(UpdateError::Archive(
        "tar.gz extraction is supported on Unix platforms only".to_owned(),
    ))
}

#[cfg(windows)]
fn extract_zip(archive_bytes: &[u8], binary_name: &str) -> Result<Vec<u8>, UpdateError> {
    use std::{
        fs,
        process::Command,
        time::{SystemTime, UNIX_EPOCH},
    };

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let staging = std::env::temp_dir().join(format!(
        "lh-update-extract-{}-{stamp}",
        std::process::id()
    ));
    fs::create_dir_all(&staging).map_err(|error| UpdateError::Archive(error.to_string()))?;
    let zip_path = staging.join("release.zip");
    let extract_dir = staging.join("out");
    let result = (|| {
        fs::write(&zip_path, archive_bytes)
            .map_err(|error| UpdateError::Archive(error.to_string()))?;
        fs::create_dir_all(&extract_dir)
            .map_err(|error| UpdateError::Archive(error.to_string()))?;
        let script = format!(
            "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
            escape_ps_single(&zip_path.display().to_string()),
            escape_ps_single(&extract_dir.display().to_string())
        );
        let output = Command::new("pwsh")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .map_err(|error| UpdateError::Archive(format!("pwsh Expand-Archive failed: {error}")))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(UpdateError::Archive(format!(
                "Expand-Archive failed: {}",
                stderr.trim()
            )));
        }
        let binary_path = extract_dir.join(binary_name);
        let metadata = fs::symlink_metadata(&binary_path).map_err(|_| {
            UpdateError::Archive(format!("archive did not contain {binary_name}"))
        })?;
        if !metadata.file_type().is_file() {
            return Err(UpdateError::Archive(format!(
                "archive entry {binary_name} is not a regular file"
            )));
        }
        let bytes =
            fs::read(&binary_path).map_err(|error| UpdateError::Archive(error.to_string()))?;
        if bytes.is_empty() {
            return Err(UpdateError::Archive(format!(
                "archive entry {binary_name} is empty"
            )));
        }
        Ok(bytes)
    })();
    let _ = fs::remove_dir_all(&staging);
    result
}

#[cfg(windows)]
fn escape_ps_single(value: &str) -> String {
    value.replace('\'', "''")
}

#[cfg(not(windows))]
fn extract_zip(_archive_bytes: &[u8], _binary_name: &str) -> Result<Vec<u8>, UpdateError> {
    Err(UpdateError::Archive(
        "zip extraction is supported on Windows platforms only".to_owned(),
    ))
}
