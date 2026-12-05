use std::{io::Write, path::Path, time::Duration};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::{
    plan::parse_rfc3339_timestamp,
    types::{ReleaseMetadata, UpdateError},
};

const METADATA_TIMEOUT_SECS: u64 = 30;
const DOWNLOAD_TIMEOUT_SECS: u64 = 300;
const MAX_METADATA_BYTES: usize = 2 * 1024 * 1024;
const MAX_CHECKSUMS_BYTES: usize = 256 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 256 * 1024 * 1024;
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

pub struct UpdateHttpClient {
    client: reqwest::Client,
}

impl UpdateHttpClient {
    pub fn new() -> Result<Self, UpdateError> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(4)
            .user_agent("lh-updater")
            .build()
            .map_err(|error| UpdateError::Download(error.to_string()))?;
        Ok(Self { client })
    }

    pub async fn fetch_latest_release_metadata(
        &self,
        url: &str,
    ) -> Result<ReleaseMetadata, UpdateError> {
        let body = self
            .get_text(
                url,
                METADATA_TIMEOUT_SECS,
                MAX_METADATA_BYTES,
                Some(GITHUB_API_ACCEPT),
            )
            .await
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

    pub async fn fetch_tag_release_metadata(
        &self,
        url: &str,
    ) -> Result<ReleaseMetadata, UpdateError> {
        let body = self
            .get_text(
                url,
                METADATA_TIMEOUT_SECS,
                MAX_METADATA_BYTES,
                Some(GITHUB_API_ACCEPT),
            )
            .await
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

    pub async fn fetch_checksums(&self, url: &str) -> Result<String, UpdateError> {
        self.get_text(url, METADATA_TIMEOUT_SECS, MAX_CHECKSUMS_BYTES, None)
            .await
            .map_err(UpdateError::Download)
    }

    pub async fn download_archive_to_file<F>(
        &self,
        url: &str,
        dest_path: &Path,
        on_progress: &mut F,
    ) -> Result<String, UpdateError>
    where
        F: FnMut(u64, Option<u64>),
    {
        let mut response = self
            .client
            .get(url)
            .timeout(Duration::from_secs(DOWNLOAD_TIMEOUT_SECS))
            .send()
            .await
            .map_err(|error| UpdateError::Download(format!("{url}: {error}")))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(UpdateError::Download(format!("{url}: HTTP {status}")));
        }
        let total_bytes = response.content_length().filter(|&value| value > 0);
        on_progress(0, total_bytes);

        let mut file = std::fs::File::create(dest_path)
            .map_err(|error| UpdateError::Download(format!("{}: {error}", dest_path.display())))?;
        let mut hasher = Sha256::new();
        let mut downloaded: u64 = 0;

        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| UpdateError::Download(format!("{url}: read failed: {error}")))?
        {
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            if downloaded > MAX_ARCHIVE_BYTES {
                return Err(UpdateError::Download(format!(
                    "{url}: response exceeded limit of {MAX_ARCHIVE_BYTES} bytes"
                )));
            }
            file.write_all(&chunk).map_err(|error| {
                UpdateError::Download(format!("{}: {error}", dest_path.display()))
            })?;
            hasher.update(&chunk);
            on_progress(downloaded, total_bytes);
        }
        file.flush()
            .map_err(|error| UpdateError::Download(format!("{}: {error}", dest_path.display())))?;
        let digest = hasher.finalize();
        Ok(encode_hex(&digest))
    }

    async fn get_text(
        &self,
        url: &str,
        timeout_secs: u64,
        max_bytes: usize,
        accept: Option<&str>,
    ) -> Result<String, String> {
        let mut request = self
            .client
            .get(url)
            .timeout(Duration::from_secs(timeout_secs));
        if let Some(value) = accept {
            request = request.header("Accept", value);
        }
        let mut response = request
            .send()
            .await
            .map_err(|error| format!("{url}: {error}"))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(format!("{url}: HTTP {status}"));
        }
        let cap = response
            .content_length()
            .and_then(|len| usize::try_from(len).ok())
            .map(|len| len.min(max_bytes))
            .unwrap_or(0);
        let mut bytes = Vec::with_capacity(cap);
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| format!("{url}: read failed: {error}"))?
        {
            if bytes.len().saturating_add(chunk.len()) > max_bytes {
                return Err(format!(
                    "{url}: response exceeded limit of {max_bytes} bytes"
                ));
            }
            bytes.extend_from_slice(&chunk);
        }
        String::from_utf8(bytes)
            .map_err(|error| format!("{url}: invalid UTF-8 response: {error}"))
    }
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

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}
