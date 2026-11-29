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

fn extract_tar_gz(archive_bytes: &[u8], binary_name: &str) -> Result<Vec<u8>, UpdateError> {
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
            return read_entry_bytes(&mut entry, binary_name);
        }
    }
    Err(UpdateError::Archive(format!(
        "archive did not contain {binary_name}"
    )))
}

fn extract_zip(archive_bytes: &[u8], binary_name: &str) -> Result<Vec<u8>, UpdateError> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(archive_bytes))
        .map_err(|error| UpdateError::Archive(error.to_string()))?;
    for index in 0..archive.len() {
        let mut file = archive
            .by_index(index)
            .map_err(|error| UpdateError::Archive(error.to_string()))?;
        let normalized = file.name().trim_start_matches("./");
        if normalized == binary_name {
            if !file.is_file() || file.is_symlink() {
                return Err(UpdateError::Archive(format!(
                    "archive entry {binary_name} is not a regular file"
                )));
            }
            return read_entry_bytes(&mut file, binary_name);
        }
    }
    Err(UpdateError::Archive(format!(
        "archive did not contain {binary_name}"
    )))
}

fn read_entry_bytes<R: std::io::Read>(
    reader: &mut R,
    binary_name: &str,
) -> Result<Vec<u8>, UpdateError> {
    let mut bytes = Vec::new();
    reader
        .read_to_end(&mut bytes)
        .map_err(|error| UpdateError::Archive(error.to_string()))?;
    if bytes.is_empty() {
        return Err(UpdateError::Archive(format!(
            "archive entry {binary_name} is empty"
        )));
    }
    Ok(bytes)
}
