use std::path::PathBuf;

use rust_i18n::t;

use super::strings::{
    ERR_ARCHIVE, ERR_CHECKSUM_MISMATCH, ERR_CHECKSUM_MISSING, ERR_DOWNLOAD, ERR_INVALID_TAG,
    ERR_METADATA, ERR_REPLACE, ERR_UNINSTALL, ERR_UNINSTALL_INTERRUPTED, ERR_UNSUPPORTED_PLATFORM,
    ERR_UPDATE_INTERRUPTED,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseVariant {
    Bundled,
    Slim,
}

impl ReleaseVariant {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bundled => "bundled",
            Self::Slim => "slim",
        }
    }
}

pub fn current_variant() -> ReleaseVariant {
    if cfg!(feature = "bundled") {
        ReleaseVariant::Bundled
    } else {
        ReleaseVariant::Slim
    }
}

pub fn current_version() -> &'static str {
    match option_env!("LH_RELEASE_VERSION") {
        Some(version) if !version.is_empty() => version,
        _ => env!("CARGO_PKG_VERSION"),
    }
}

pub fn version_line() -> String {
    format!("lh {} ({})", current_version(), current_variant().as_str())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateOptions {
    pub version: Option<String>,
    pub check_only: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UninstallOptions {
    pub yes: bool,
    pub remove_data: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ReleaseMetadata {
    pub tag_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateOutcome {
    pub current_tag: String,
    pub target_tag: String,
    pub variant: ReleaseVariant,
    pub binary_path: PathBuf,
    pub updated: bool,
    pub check_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UninstallOutcome {
    pub removed_binary: PathBuf,
    pub user_data_directory: PathBuf,
    pub config_directory: PathBuf,
    pub cache_directory: PathBuf,
    pub state_directory: PathBuf,
    pub removed_user_data: bool,
    pub removed_cache: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateError {
    UnsupportedPlatform(String),
    InvalidTag(String),
    Metadata(String),
    Download(String),
    ChecksumMissing(String),
    ChecksumMismatch {
        asset: String,
        expected: String,
        actual: String,
    },
    Archive(String),
    Replace(String),
    Uninstall(String),
    UpdateInterrupted,
    UninstallInterrupted {
        remaining: Vec<PathBuf>,
    },
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::UnsupportedPlatform(detail) => {
                t!(ERR_UNSUPPORTED_PLATFORM, detail = detail.as_str()).to_string()
            }
            Self::InvalidTag(tag) => t!(ERR_INVALID_TAG, tag = tag.as_str()).to_string(),
            Self::Metadata(detail) => t!(ERR_METADATA, detail = detail.as_str()).to_string(),
            Self::Download(detail) => t!(ERR_DOWNLOAD, detail = detail.as_str()).to_string(),
            Self::ChecksumMissing(asset) => {
                t!(ERR_CHECKSUM_MISSING, asset = asset.as_str()).to_string()
            }
            Self::ChecksumMismatch {
                asset,
                expected,
                actual,
            } => t!(
                ERR_CHECKSUM_MISMATCH,
                asset = asset.as_str(),
                expected = expected.as_str(),
                actual = actual.as_str()
            )
            .to_string(),
            Self::Archive(detail) => t!(ERR_ARCHIVE, detail = detail.as_str()).to_string(),
            Self::Replace(detail) => t!(ERR_REPLACE, detail = detail.as_str()).to_string(),
            Self::Uninstall(detail) => t!(ERR_UNINSTALL, detail = detail.as_str()).to_string(),
            Self::UpdateInterrupted => t!(ERR_UPDATE_INTERRUPTED).to_string(),
            Self::UninstallInterrupted { remaining } => {
                let paths: Vec<String> = remaining
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect();
                t!(ERR_UNINSTALL_INTERRUPTED, paths = paths.join(", ")).to_string()
            }
        };
        formatter.write_str(&text)
    }
}

impl std::error::Error for UpdateError {}
