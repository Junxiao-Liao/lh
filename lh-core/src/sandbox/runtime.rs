use std::path::Path;

use microsandbox::{
    LocalBackend, Sandbox,
    backend::set_default_backend,
    sandbox::SandboxStatus,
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
        cleanup_stopped_sandboxes().await;
        Ok::<(), SandboxError>(())
    })
    .await?;
    Ok(())
}

async fn cleanup_stopped_sandboxes() {
    let mut cursor: Option<String> = None;
    let mut stale = Vec::new();
    loop {
        let result = Sandbox::list_with(|query| {
            let query = query.limit(100);
            match cursor.as_deref() {
                Some(cursor) => query.cursor(cursor),
                None => query,
            }
        })
        .await;
        let Ok(page) = result else {
            break;
        };
        for handle in page.sandboxes {
            if handle.name().starts_with("lh-")
                && matches!(
                    handle.status_snapshot(),
                    SandboxStatus::Created | SandboxStatus::Stopped | SandboxStatus::Crashed
                )
            {
                stale.push(handle);
            }
        }
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    for handle in stale {
        let _ = handle.remove().await;
    }
}