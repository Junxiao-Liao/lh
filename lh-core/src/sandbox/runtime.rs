use std::path::Path;

use microsandbox::{
    LocalBackend,
    backend::set_default_backend,
    setup::{InstallOptions, ensure_runtime},
};
use tokio::sync::OnceCell;

use super::error::SandboxError;

static INIT: OnceCell<()> = OnceCell::const_new();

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