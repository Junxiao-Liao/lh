use std::{io::Read, time::Duration};

use serde::Deserialize;

use super::types::{ReleaseMetadata, UpdateError};

const METADATA_TIMEOUT_SECS: u64 = 30;
const DOWNLOAD_TIMEOUT_SECS: u64 = 300;
const MAX_METADATA_BYTES: usize = 2 * 1024 * 1024;
const MAX_CHECKSUMS_BYTES: usize = 256 * 1024;
const MAX_ARCHIVE_BYTES: usize = 256 * 1024 * 1024;

#[derive(Deserialize)]
struct RawRelease {
    tag_name: String,
}

pub fn fetch_release_metadata(url: &str) -> Result<ReleaseMetadata, UpdateError> {
    let body = http_get_text(url, METADATA_TIMEOUT_SECS, MAX_METADATA_BYTES)
        .map_err(UpdateError::Metadata)?;
    let parsed: RawRelease = serde_json::from_str(&body)
        .map_err(|error| UpdateError::Metadata(format!("{url}: {error}")))?;
    let tag_name = parsed.tag_name.trim().to_owned();
    if tag_name.is_empty() {
        return Err(UpdateError::Metadata(format!(
            "{url}: release metadata missing tag_name"
        )));
    }
    Ok(ReleaseMetadata { tag_name })
}

pub fn fetch_checksums(url: &str) -> Result<String, UpdateError> {
    http_get_text(url, METADATA_TIMEOUT_SECS, MAX_CHECKSUMS_BYTES).map_err(UpdateError::Download)
}

pub fn fetch_archive(url: &str) -> Result<Vec<u8>, UpdateError> {
    http_get_bytes(url, DOWNLOAD_TIMEOUT_SECS, MAX_ARCHIVE_BYTES).map_err(UpdateError::Download)
}

fn http_get_text(url: &str, timeout_secs: u64, max_bytes: usize) -> Result<String, String> {
    let bytes = http_get_bytes(url, timeout_secs, max_bytes)?;
    String::from_utf8(bytes).map_err(|error| format!("{url}: invalid UTF-8 response: {error}"))
}

fn http_get_bytes(url: &str, timeout_secs: u64, max_bytes: usize) -> Result<Vec<u8>, String> {
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let response = agent
        .get(url)
        .header("User-Agent", "lh-updater")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|error| format!("{url}: {error}"))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("{url}: HTTP {status}"));
    }
    let mut reader = response.into_body().into_reader();
    let mut out = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let count = reader
            .read(&mut chunk)
            .map_err(|error| format!("{url}: read failed: {error}"))?;
        if count == 0 {
            break;
        }
        if out.len().saturating_add(count) > max_bytes {
            return Err(format!(
                "{url}: response exceeded limit of {max_bytes} bytes"
            ));
        }
        out.extend_from_slice(&chunk[..count]);
    }
    Ok(out)
}
