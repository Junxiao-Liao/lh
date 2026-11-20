//! The microsandbox runtime bundle under the user cache. The SDK spawns one
//! child VMM per sandbox; the runtime (msb binary + guest kernel firmware) is
//! downloaded once into the cache and resolved offline thereafter. The local
//! backend is installed as the process-wide default once; each created sandbox
//! carries the backend it was created on.

use std::path::Path;

use microsandbox::{
    LocalBackend,
    backend::set_default_backend,
    setup::{InstallOptions, ensure_runtime},
};
use tokio::sync::OnceCell;

use super::error::SandboxError;

static INIT: OnceCell<()> = OnceCell::const_new();

/// Ensure the runtime bundle is present and the local backend is the default.
/// The first call may download the release bundle; later calls resolve offline.
pub async fn ensure_backend(cache_dir: &Path) -> Result<(), SandboxError> {
    INIT.get_or_try_init(|| async {
        let backend = LocalBackend::builder()
            .home(cache_dir)
            .build()
            .await
            .map_err(|error| SandboxError::RuntimeUnavailable {
                detail: error.to_string(),
            })?;
        ensure_runtime(backend.config(), InstallOptions::default())
            .await
            .map_err(|error| SandboxError::RuntimeUnavailable {
                detail: error.to_string(),
            })?;
        set_default_backend(backend);
        Ok::<(), SandboxError>(())
    })
    .await?;
    Ok(())
}