//! The file-I/O seam for the read, edit and write tools. The pure dialect,
//! diff and revision machinery stays on the host; only the byte reads and
//! writes cross this trait. The host implementation uses the local filesystem,
//! and the bundled sandbox implements it over the guest's filesystem so a
//! mutation lands inside the guest's access range.

use std::path::Path;

use crate::{
    project_state::write_atomic,
    tools::{ExecutionLocation, files::ReadFailure},
};

#[async_trait::async_trait]
pub trait FileAccess: Send + Sync {
    fn location(&self) -> ExecutionLocation;
    async fn read_bytes(&self, path: &Path) -> Result<Vec<u8>, ReadFailure>;
    async fn is_file(&self, path: &Path) -> Result<bool, String>;
    async fn write_atomic(&self, path: &Path, bytes: &[u8]) -> Result<(), String>;
    async fn remove(&self, path: &Path) -> Result<(), String>;
}

/// The slim-release file access: ordinary host filesystem operations.
pub struct HostFileAccess;

#[async_trait::async_trait]
impl FileAccess for HostFileAccess {
    fn location(&self) -> ExecutionLocation {
        ExecutionLocation::Host
    }

    async fn read_bytes(&self, path: &Path) -> Result<Vec<u8>, ReadFailure> {
        let path = path.to_path_buf();
        tokio::task::spawn_blocking(move || super::reading::read_bytes(&path))
            .await
            .map_err(|error| ReadFailure::Io(std::io::Error::other(error.to_string())))?
    }

    async fn is_file(&self, path: &Path) -> Result<bool, String> {
        let path = path.to_path_buf();
        tokio::task::spawn_blocking(move || {
            std::fs::metadata(&path)
                .map(|metadata| metadata.is_file())
                .map_err(|error| error.to_string())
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