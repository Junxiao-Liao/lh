use rust_i18n::t;
use std::path::{Path, PathBuf};

use crate::project_state::write_atomic;
use crate::tools::{
    ExecutionLocation,
    files::{LineRange, ReadFailure, ScannedFile},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FileStat {
    RegularFile,
    Directory,
    NotFound,
    BrokenSymlink { target: PathBuf },
    SpecialFile { kind: SpecialFileKind },
    PermissionDenied,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpecialFileKind {
    #[cfg(unix)]
    Fifo,
    #[cfg(unix)]
    Socket,
    #[cfg(unix)]
    CharacterDevice,
    #[cfg(unix)]
    BlockDevice,
    Other,
}

impl SpecialFileKind {
    #[cfg(unix)]
    pub(crate) fn as_str(&self) -> std::borrow::Cow<'static, str> {
        match self {
            Self::Fifo => t!(super::super::strings::KIND_NAMED_PIPE),
            Self::Socket => t!(super::super::strings::KIND_SOCKET),
            Self::CharacterDevice => t!(super::super::strings::KIND_CHARACTER_DEVICE),
            Self::BlockDevice => t!(super::super::strings::KIND_BLOCK_DEVICE),
            Self::Other => t!(super::super::strings::KIND_SPECIAL_FILE),
        }
    }

    #[cfg(not(unix))]
    pub(crate) fn as_str(&self) -> std::borrow::Cow<'static, str> {
        match self {
            Self::Other => t!(super::super::strings::KIND_SPECIAL_FILE),
        }
    }
}

impl FileStat {
    pub(crate) fn why_not_a_file(&self, shown_path: &str) -> Option<String> {
        match self {
            Self::Directory => {
                Some(t!(super::super::strings::IS_DIRECTORY, path = shown_path).to_string())
            }
            Self::SpecialFile { kind } => Some(
                t!(
                    super::super::strings::SPECIAL_FILE,
                    path = shown_path,
                    kind = kind.as_str()
                )
                .to_string(),
            ),
            Self::RegularFile
            | Self::NotFound
            | Self::BrokenSymlink { .. }
            | Self::PermissionDenied => None,
        }
    }
}

#[async_trait::async_trait]
pub(crate) trait FileAccess: Send + Sync {
    fn location(&self) -> ExecutionLocation;
    async fn read_bytes(&self, path: &Path, limit: u64) -> Result<Vec<u8>, ReadFailure>;
    async fn scan(&self, path: &Path, range: LineRange) -> Result<ScannedFile, ReadFailure>;
    async fn stat(&self, path: &Path) -> Result<FileStat, String>;
    async fn write_atomic(&self, path: &Path, bytes: &[u8]) -> Result<(), String>;
    async fn remove(&self, path: &Path) -> Result<(), String>;
}

pub(crate) fn classify(path: &Path) -> std::io::Result<FileStat> {
    let metadata = std::fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() {
        return match std::fs::metadata(path) {
            Ok(target) => Ok(classify_metadata(&target)),
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                let target = std::fs::read_link(path).unwrap_or_default();
                Ok(FileStat::BrokenSymlink { target })
            }
            Err(source) if source.kind() == std::io::ErrorKind::PermissionDenied => {
                Ok(FileStat::PermissionDenied)
            }
            Err(source) => Err(source),
        };
    }
    Ok(classify_metadata(&metadata))
}

fn classify_metadata(metadata: &std::fs::Metadata) -> FileStat {
    if metadata.is_file() {
        return FileStat::RegularFile;
    }
    if metadata.is_dir() {
        return FileStat::Directory;
    }
    FileStat::SpecialFile {
        kind: special_kind(metadata),
    }
}

#[cfg(unix)]
fn special_kind(metadata: &std::fs::Metadata) -> SpecialFileKind {
    use std::os::unix::fs::FileTypeExt;

    let file_type = metadata.file_type();
    if file_type.is_fifo() {
        SpecialFileKind::Fifo
    } else if file_type.is_socket() {
        SpecialFileKind::Socket
    } else if file_type.is_char_device() {
        SpecialFileKind::CharacterDevice
    } else if file_type.is_block_device() {
        SpecialFileKind::BlockDevice
    } else {
        SpecialFileKind::Other
    }
}

#[cfg(not(unix))]
fn special_kind(_metadata: &std::fs::Metadata) -> SpecialFileKind {
    SpecialFileKind::Other
}

fn stat_error(error: &std::io::Error) -> Result<FileStat, String> {
    match error.kind() {
        std::io::ErrorKind::NotFound => Ok(FileStat::NotFound),
        std::io::ErrorKind::PermissionDenied => Ok(FileStat::PermissionDenied),
        _ => Err(error.to_string()),
    }
}

async fn read_in_background<T: Send + 'static>(
    read: impl FnOnce() -> Result<T, ReadFailure> + Send + 'static,
) -> Result<T, ReadFailure> {
    tokio::task::spawn_blocking(read)
        .await
        .map_err(|error| ReadFailure::Io(std::io::Error::other(error.to_string())))?
}

pub(crate) struct HostFileAccess;

#[async_trait::async_trait]
impl FileAccess for HostFileAccess {
    fn location(&self) -> ExecutionLocation {
        ExecutionLocation::Host
    }

    async fn read_bytes(&self, path: &Path, limit: u64) -> Result<Vec<u8>, ReadFailure> {
        let path = path.to_path_buf();
        read_in_background(move || super::reading::read_bytes(&path, limit)).await
    }

    async fn scan(&self, path: &Path, range: LineRange) -> Result<ScannedFile, ReadFailure> {
        let path = path.to_path_buf();
        read_in_background(move || super::scan::scan(&path, range)).await
    }

    async fn stat(&self, path: &Path) -> Result<FileStat, String> {
        let path = path.to_path_buf();
        tokio::task::spawn_blocking(move || match classify(&path) {
            Ok(stat) => Ok(stat),
            Err(error) => stat_error(&error),
        })
        .await
        .map_err(|error| error.to_string())?
    }

    async fn write_atomic(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
        let path = path.to_path_buf();
        let bytes = bytes.to_vec();
        tokio::task::spawn_blocking(move || write_atomic(&path, &bytes))
            .await
            .map_err(|error| error.to_string())?
            .map_err(|error| error.to_string())
    }

    async fn remove(&self, path: &Path) -> Result<(), String> {
        let path = path.to_path_buf();
        tokio::task::spawn_blocking(move || std::fs::remove_file(&path))
            .await
            .map_err(|error| error.to_string())?
            .map_err(|error| error.to_string())
    }
}
