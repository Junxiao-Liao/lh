use std::path::Path;

use rust_i18n::t;
use sha2::{Digest, Sha256};

use super::{
    strings::{
        CHECK_AVAILABLE, CHECK_UP_TO_DATE, UNINSTALLED, UNINSTALLED_PURGED, UPDATED, UP_TO_DATE,
    },
    types::{ReleaseVariant, UninstallOutcome, UpdateError, UpdateOutcome},
};

pub const DEFAULT_GITHUB_REPO: &str = "Junxiao-Liao/lh";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveFormat {
    TarGz,
    Zip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlatformTarget {
    pub triple: &'static str,
    pub format: ArchiveFormat,
    pub binary_name: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseEndpoints {
    pub api_base: String,
    pub download_base: String,
}

impl ReleaseEndpoints {
    pub fn resolve(
        repo: Option<&str>,
        api_override: Option<&str>,
        download_override: Option<&str>,
    ) -> Self {
        let repo = repo
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(DEFAULT_GITHUB_REPO);
        let api_base = api_override
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| value.trim_end_matches('/').to_owned())
            .unwrap_or_else(|| format!("https://api.github.com/repos/{repo}/releases"));
        let download_base = download_override
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| value.trim_end_matches('/').to_owned())
            .unwrap_or_else(|| format!("https://github.com/{repo}/releases/download"));
        Self {
            api_base,
            download_base,
        }
    }

    pub fn metadata_url(&self, requested_tag: Option<&str>) -> String {
        match requested_tag {
            Some(tag) => format!("{}/tags/{tag}", self.api_base),
            None => format!("{}/latest", self.api_base),
        }
    }

    pub fn checksums_url(&self, tag: &str) -> String {
        format!("{}/{tag}/SHA256SUMS.txt", self.download_base)
    }

    pub fn asset_url(&self, tag: &str, asset_name: &str) -> String {
        format!("{}/{tag}/{asset_name}", self.download_base)
    }
}

pub fn platform_target(os: &str, arch: &str) -> Result<PlatformTarget, UpdateError> {
    match (os, arch) {
        ("linux", "x86_64") => Ok(PlatformTarget {
            triple: "x86_64-unknown-linux-gnu",
            format: ArchiveFormat::TarGz,
            binary_name: "lh",
        }),
        ("macos", "aarch64") => Ok(PlatformTarget {
            triple: "aarch64-apple-darwin",
            format: ArchiveFormat::TarGz,
            binary_name: "lh",
        }),
        ("windows", "x86_64") => Ok(PlatformTarget {
            triple: "x86_64-pc-windows-msvc",
            format: ArchiveFormat::Zip,
            binary_name: "lh.exe",
        }),
        _ => Err(UpdateError::UnsupportedPlatform(format!("{os}/{arch}"))),
    }
}

pub fn asset_name(variant: ReleaseVariant, target: PlatformTarget) -> String {
    let ext = match target.format {
        ArchiveFormat::TarGz => "tar.gz",
        ArchiveFormat::Zip => "zip",
    };
    format!("lh-{}-{}.{ext}", variant.as_str(), target.triple)
}

pub fn normalize_tag(raw: &str) -> Result<String, UpdateError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.chars().any(char::is_whitespace)
    {
        return Err(UpdateError::InvalidTag(raw.to_owned()));
    }
    if trimmed.starts_with('v') {
        Ok(trimmed.to_owned())
    } else {
        Ok(format!("v{trimmed}"))
    }
}

pub fn current_release_tag(version: &str) -> String {
    if version.starts_with('v') {
        version.to_owned()
    } else {
        format!("v{version}")
    }
}

pub fn same_release(current_version: &str, target_tag: &str) -> bool {
    current_version.trim().trim_start_matches('v') == target_tag.trim().trim_start_matches('v')
}

pub fn is_up_to_date(current_version: &str, target_tag: &str) -> bool {
    if same_release(current_version, target_tag) {
        return true;
    }
    match (parse_semver(current_version), parse_semver(target_tag)) {
        (Some(cur), Some(tgt)) => cur >= tgt,
        _ => false,
    }
}

fn parse_semver(raw: &str) -> Option<(u64, u64, u64, bool, String)> {
    let clean = raw.trim().trim_start_matches('v');
    let (core, pre) = match clean.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (clean, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    let is_stable = pre.is_none();
    Some((major, minor, patch, is_stable, pre.unwrap_or("").to_owned()))
}

pub fn find_expected_checksum(checksums_text: &str, asset: &str) -> Result<String, UpdateError> {
    for line in checksums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(raw_name) = parts.next() else {
            continue;
        };
        let normalized_name = raw_name.trim_start_matches('*').trim_start_matches("./");
        if normalized_name == asset && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Ok(hash.to_ascii_lowercase());
        }
    }
    Err(UpdateError::ChecksumMissing(asset.to_owned()))
}

pub fn verify_sha256(bytes: &[u8], expected_hex: &str, asset: &str) -> Result<(), UpdateError> {
    let digest = Sha256::digest(bytes);
    let actual = hex_encode(&digest);
    let expected = expected_hex.to_ascii_lowercase();
    if actual != expected {
        return Err(UpdateError::ChecksumMismatch {
            asset: asset.to_owned(),
            expected,
            actual,
        });
    }
    Ok(())
}

pub fn format_update_outcome(outcome: &UpdateOutcome, user_data_dir: &Path) -> String {
    if outcome.check_only {
        if is_up_to_date(&outcome.current_tag, &outcome.target_tag) {
            return t!(
                CHECK_UP_TO_DATE,
                current = outcome.current_tag.as_str(),
                variant = outcome.variant.as_str()
            )
            .to_string();
        }
        return t!(
            CHECK_AVAILABLE,
            current = outcome.current_tag.as_str(),
            target = outcome.target_tag.as_str(),
            variant = outcome.variant.as_str()
        )
        .to_string();
    }
    if !outcome.updated {
        return t!(
            UP_TO_DATE,
            current = outcome.current_tag.as_str(),
            variant = outcome.variant.as_str()
        )
        .to_string();
    }
    t!(
        UPDATED,
        current = outcome.current_tag.as_str(),
        target = outcome.target_tag.as_str(),
        variant = outcome.variant.as_str(),
        path = outcome.binary_path.display().to_string(),
        state = user_data_dir.display().to_string()
    )
    .to_string()
}

pub fn format_uninstall_outcome(outcome: &UninstallOutcome) -> String {
    let key = if outcome.removed_user_data {
        UNINSTALLED_PURGED
    } else {
        UNINSTALLED
    };
    t!(
        key,
        binary = outcome.removed_binary.display().to_string(),
        state = outcome.user_data_directory.display().to_string()
    )
    .to_string()
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}
