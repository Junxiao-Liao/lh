use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Write},
    path::Path,
};

use rust_i18n::t;

use super::{
    plan::ArchiveFormat,
    strings::{
        ERR_ARCHIVE_EMPTY, ERR_ARCHIVE_MISSING_BINARY, ERR_ARCHIVE_NOT_FILE, ERR_ARCHIVE_TOO_LARGE,
    },
    types::UpdateError,
};

const MAX_BINARY_BYTES: u64 = 2 * 1024 * 1024 * 1024;

pub(super) fn extract_binary_to_file(
    archive_path: &Path,
    format: ArchiveFormat,
    binary_name: &str,
    dest_path: &Path,
) -> Result<(), UpdateError> {
    match format {
        ArchiveFormat::TarGz => extract_tar_gz_to_file(archive_path, binary_name, dest_path),
        ArchiveFormat::Zip => extract_zip_to_file(archive_path, binary_name, dest_path),
    }
}

fn extract_tar_gz_to_file(
    archive_path: &Path,
    binary_name: &str,
    dest_path: &Path,
) -> Result<(), UpdateError> {
    let file = File::open(archive_path).map_err(|error| UpdateError::Archive(error.to_string()))?;
    let decoder = flate2::read::GzDecoder::new(BufReader::new(file));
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
            .map_or("", |value| value.trim_start_matches("./"));
        if normalized == binary_name {
            if !entry.header().entry_type().is_file() {
                return Err(UpdateError::Archive(
                    t!(ERR_ARCHIVE_NOT_FILE, name = binary_name).to_string(),
                ));
            }
            return copy_bounded(&mut entry, binary_name, dest_path);
        }
    }
    Err(UpdateError::Archive(
        t!(ERR_ARCHIVE_MISSING_BINARY, name = binary_name).to_string(),
    ))
}

fn extract_zip_to_file(
    archive_path: &Path,
    binary_name: &str,
    dest_path: &Path,
) -> Result<(), UpdateError> {
    let file = File::open(archive_path).map_err(|error| UpdateError::Archive(error.to_string()))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|error| UpdateError::Archive(error.to_string()))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| UpdateError::Archive(error.to_string()))?;
        let is_binary = entry
            .name()
            .map_err(|error| UpdateError::Archive(error.to_string()))?
            .trim_start_matches("./")
            == binary_name;
        if is_binary {
            if !entry.is_file() || entry.is_symlink() {
                return Err(UpdateError::Archive(
                    t!(ERR_ARCHIVE_NOT_FILE, name = binary_name).to_string(),
                ));
            }
            return copy_bounded(&mut entry, binary_name, dest_path);
        }
    }
    Err(UpdateError::Archive(
        t!(ERR_ARCHIVE_MISSING_BINARY, name = binary_name).to_string(),
    ))
}

fn copy_bounded<R: Read>(
    reader: &mut R,
    binary_name: &str,
    dest_path: &Path,
) -> Result<(), UpdateError> {
    let output =
        File::create(dest_path).map_err(|error| UpdateError::Archive(error.to_string()))?;
    let mut writer = BufWriter::new(output);
    let mut buffer = [0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|error| UpdateError::Archive(error.to_string()))?;
        if read == 0 {
            break;
        }
        total = total.saturating_add(read as u64);
        if total > MAX_BINARY_BYTES {
            return Err(UpdateError::Archive(
                t!(
                    ERR_ARCHIVE_TOO_LARGE,
                    name = binary_name,
                    limit = MAX_BINARY_BYTES.to_string()
                )
                .to_string(),
            ));
        }
        let Some(slice) = buffer.get(..read) else {
            break;
        };
        writer
            .write_all(slice)
            .map_err(|error| UpdateError::Archive(error.to_string()))?;
    }
    writer
        .flush()
        .map_err(|error| UpdateError::Archive(error.to_string()))?;
    if total == 0 {
        return Err(UpdateError::Archive(
            t!(ERR_ARCHIVE_EMPTY, name = binary_name).to_string(),
        ));
    }
    Ok(())
}
