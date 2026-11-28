use std::{io::Read, time::Duration};

use serde::Deserialize;

use super::{
    plan::parse_rfc3339_timestamp,
    types::{ReleaseMetadata, UpdateError},
};

const METADATA_TIMEOUT_SECS: u64 = 30;
const DOWNLOAD_TIMEOUT_SECS: u64 = 300;
const MAX_METADATA_BYTES: usize = 2 * 1024 * 1024;
const MAX_CHECKSUMS_BYTES: usize = 256 * 1024;
const MAX_ARCHIVE_BYTES: usize = 256 * 1024 * 1024;
const GITHUB_API_ACCEPT: &str = "application/vnd.github+json";

#[derive(Deserialize)]
struct RawRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    created_at: Option<String>,
}

pub fn fetch_latest_release_metadata(url: &str) -> Result<ReleaseMetadata, UpdateError> {
    let body = http_get_text(
        url,
        METADATA_TIMEOUT_SECS,
        MAX_METADATA_BYTES,
        Some(GITHUB_API_ACCEPT),
    )
    .map_err(UpdateError::Metadata)?;
    let releases: Vec<RawRelease> = serde_json::from_str(&body)
        .map_err(|error| UpdateError::Metadata(format!("{url}: {error}")))?;
    let latest = releases
        .into_iter()
        .filter(|release| !release.draft && !release.tag_name.trim().is_empty())
        .max_by_key(release_timestamp)
        .ok_or_else(|| UpdateError::Metadata(format!("{url}: no published releases found")))?;
    Ok(ReleaseMetadata {
        tag_name: latest.tag_name.trim().to_owned(),
    })
}

pub fn fetch_tag_release_metadata(url: &str) -> Result<ReleaseMetadata, UpdateError> {
    let body = http_get_text(
        url,
        METADATA_TIMEOUT_SECS,
        MAX_METADATA_BYTES,
        Some(GITHUB_API_ACCEPT),
    )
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

fn release_timestamp(release: &RawRelease) -> Option<(i64, u32)> {
    release
        .published_at
        .as_deref()
        .and_then(parse_rfc3339_timestamp)
        .or_else(|| {
            release
                .created_at
                .as_deref()
                .and_then(parse_rfc3339_timestamp)
        })
}

pub fn fetch_checksums(url: &str) -> Result<String, UpdateError> {
    http_get_text(url, METADATA_TIMEOUT_SECS, MAX_CHECKSUMS_BYTES, None)
        .map_err(UpdateError::Download)
}

pub fn fetch_archive_with_progress<F>(url: &str, on_progress: &mut F) -> Result<Vec<u8>, UpdateError>
where
    F: FnMut(u64, Option<u64>),
{
    http_get_bytes(url, DOWNLOAD_TIMEOUT_SECS, MAX_ARCHIVE_BYTES, None, Some(on_progress))
        .map_err(UpdateError::Download)
}

fn http_get_text(
    url: &str,
    timeout_secs: u64,
    max_bytes: usize,
    accept: Option<&str>,
) -> Result<String, String> {
    let bytes = http_get_bytes(url, timeout_secs, max_bytes, accept, None)?;
    String::from_utf8(bytes).map_err(|error| format!("{url}: invalid UTF-8 response: {error}"))
}

fn http_get_bytes(
    url: &str,
    timeout_secs: u64,
    max_bytes: usize,
    accept: Option<&str>,
    mut on_progress: Option<&mut dyn FnMut(u64, Option<u64>)>,
) -> Result<Vec<u8>, String> {
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let request = agent.get(url).header("User-Agent", "lh-updater");
    let request = match accept {
        Some(value) => request.header("Accept", value),
        None => request,
    };
    let response = request
        .call()
        .map_err(|error| format!("{url}: {error}"))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("{url}: HTTP {status}"));
    }
    let total_bytes = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|text| text.trim().parse::<u64>().ok())
        .filter(|&value| value > 0);
    if let Some(callback) = on_progress.as_deref_mut() {
        callback(0, total_bytes);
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
        if let Some(callback) = on_progress.as_deref_mut() {
            callback(out.len() as u64, total_bytes);
        }
    }
    Ok(out)
}
