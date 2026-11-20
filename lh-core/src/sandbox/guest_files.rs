//! The bundled file access: reads and writes cross into the guest filesystem
//! so a mutation lands inside the guest's access range. The pure dialect and
//! diff machinery stays on the host. An approved outside-workspace read is
//! exposed as a once-scoped mount; an approved `.agents/` write makes that
//! tree writable for the grant's lifetime. Writes elsewhere outside the
//! workspace are not possible from the guest.

use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use microsandbox::{MicrosandboxError, sandbox::{FsEntryKind, FsSetAttrs}};

use crate::{
    project_state::project_agents_directory,
    tools::{
        ExecutionLocation, FileAccess,
        files::{MAX_FILE_BYTES, ReadFailure},
    },
};

use super::session_sandbox::SessionSandbox;

pub struct GuestFileAccess {
    sandbox: Arc<SessionSandbox>,
}

impl GuestFileAccess {
    pub fn new(sandbox: Arc<SessionSandbox>) -> Self {
        Self { sandbox }
    }

    async fn expose_read(&self, path: &Path) {
        if !path.starts_with(self.sandbox.workspace_root()) {
            self.sandbox.grant_once_paths(&[path.to_path_buf()]).await;
        }
    }

    async fn expose_write(&self, path: &Path) {
        let agents = project_agents_directory(self.sandbox.workspace_root());
        if path.starts_with(agents) {
            self.sandbox.grant_once_harness_write().await;
        }
    }
}

#[async_trait::async_trait]
impl FileAccess for GuestFileAccess {
    fn location(&self) -> ExecutionLocation {
        ExecutionLocation::Sandbox
    }

    async fn read_bytes(&self, path: &Path) -> Result<Vec<u8>, ReadFailure> {
        self.expose_read(path).await;
        let guest = self
            .sandbox
            .guest()
            .await
            .map_err(|error| ReadFailure::Io(io::Error::other(error.to_string())))?;
        let path_str = path.display().to_string();
        let metadata = guest
            .fs()
            .stat_with_follow(&path_str, true)
            .await
            .map_err(|error| ReadFailure::Io(io_error(error)))?;
        if metadata.size > MAX_FILE_BYTES {
            return Err(ReadFailure::TooLarge {
                bytes: metadata.size,
            });
        }
        let bytes = guest
            .fs()
            .read(&path_str)
            .await
            .map_err(|error| ReadFailure::Io(io_error(error)))?;
        Ok(bytes.to_vec())
    }

    async fn is_file(&self, path: &Path) -> Result<bool, String> {
        let guest = self.sandbox.guest().await.map_err(|error| error.to_string())?;
        let metadata = guest
            .fs()
            .stat_with_follow(&path.display().to_string(), true)
            .await
            .map_err(|error| error.to_string())?;
        Ok(matches!(metadata.kind, FsEntryKind::File))
    }

    async fn write_atomic(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
        self.expose_write(path).await;
        let guest = self.sandbox.guest().await.map_err(|error| error.to_string())?;
        let fs = guest.fs();
        let path_str = path.display().to_string();
        let temp = temp_path(path);
        let temp_str = temp.display().to_string();
        fs.write(&temp_str, bytes)
            .await
            .map_err(|error| error.to_string())?;
        if let Err(error) = fs.rename(&temp_str, &path_str).await {
            let _ = fs.remove(&temp_str).await;
            return Err(error.to_string());
        }
        // The agent writes as guest root; hand the file to the guest user so
        // later guest commands can modify what the file tools created.
        let identity = self.sandbox.identity();
        fs.set_stat(
            &path_str,
            true,
            FsSetAttrs {
                uid: Some(identity.uid),
                gid: Some(identity.gid),
                ..FsSetAttrs::default()
            },
        )
        .await
        .map_err(|error| error.to_string())?;
        Ok(())
    }

    async fn remove(&self, path: &Path) -> Result<(), String> {
        let guest = self.sandbox.guest().await.map_err(|error| error.to_string())?;
        guest
            .fs()
            .remove(&path.display().to_string())
            .await
            .map_err(|error| error.to_string())
    }
}

fn temp_path(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_owned());
    path.with_file_name(format!(".{file_name}.lh-tmp-{}", uuid::Uuid::new_v4()))
}

/// Preserve a not-found classification so callers can distinguish a missing
/// file from a failed read; the SDK surfaces guest errno through the message.
fn io_error(error: MicrosandboxError) -> io::Error {
    match error {
        MicrosandboxError::Io(source) => source,
        other => {
            let message = other.to_string();
            let lower = message.to_ascii_lowercase();
            if lower.contains("no such file") || lower.contains("not found") || lower.contains("enoent")
            {
                io::Error::new(io::ErrorKind::NotFound, message)
            } else {
                io::Error::other(message)
            }
        }
    }
}