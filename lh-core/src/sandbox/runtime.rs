use rust_i18n::t;
use std::{path::Path, time::Duration};

use microsandbox::{
    LocalBackend, Sandbox,
    backend::set_default_backend,
    sandbox::SandboxStatus,
    setup::{InstallOptions, ensure_runtime, is_runtime_installed},
};
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;

use super::{
    error::SandboxError,
    progress::{SandboxProgress, SandboxProgressStage},
};

static INIT: OnceCell<()> = OnceCell::const_new();

const RUNTIME_INSTALL_ATTEMPTS: usize = 3;

pub(super) async fn ensure_backend(
    cache_dir: &Path,
    cancel: &CancellationToken,
    on_progress: &(dyn Fn(&SandboxProgress) + Send + Sync),
) -> Result<(), SandboxError> {
    if cancel.is_cancelled() {
        return Err(SandboxError::Interrupted);
    }
    Box::pin(INIT.get_or_try_init(|| async {
        let backend = Box::pin(LocalBackend::builder().home(cache_dir).build())
            .await
            .map_err(|error| SandboxError::RuntimeUnavailable {
                detail: error.to_string(),
            })?;
        install_runtime_with_retries(backend.config(), cancel, on_progress).await?;
        set_default_backend(backend);
        tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(SandboxError::Interrupted),
            _ = cleanup_stopped_sandboxes(cache_dir) => {}
        }
        Ok::<(), SandboxError>(())
    }))
    .await?;
    Ok(())
}

pub(super) async fn runtime_already_installed(cache_dir: &Path) -> bool {
    match Box::pin(LocalBackend::builder().home(cache_dir).build()).await {
        Ok(backend) => is_runtime_installed(backend.config()),
        Err(_) => false,
    }
}

async fn install_runtime_with_retries(
    config: &microsandbox::config::GlobalConfig,
    cancel: &CancellationToken,
    on_progress: &(dyn Fn(&SandboxProgress) + Send + Sync),
) -> Result<(), SandboxError> {
    if is_runtime_installed(config) {
        return Ok(());
    }
    for attempt in 1..=RUNTIME_INSTALL_ATTEMPTS {
        if cancel.is_cancelled() {
            return Err(SandboxError::Interrupted);
        }
        if attempt == 1 {
            on_progress(&SandboxProgress::status(
                SandboxProgressStage::DownloadingRuntime,
                t!(crate::sandbox::strings::PROGRESS_DOWNLOADING_RUNTIME).to_string(),
            ));
        } else {
            on_progress(&SandboxProgress::status(
                SandboxProgressStage::RetryingRuntime,
                t!(
                    crate::sandbox::strings::PROGRESS_RETRYING_RUNTIME,
                    attempt = attempt.to_string(),
                    total = RUNTIME_INSTALL_ATTEMPTS.to_string()
                )
                .to_string(),
            ));
        }
        let result = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(SandboxError::Interrupted),
            result = ensure_runtime(config, InstallOptions::default()) => result,
        };
        match result {
            Ok(_) => return Ok(()),
            Err(error) if attempt < RUNTIME_INSTALL_ATTEMPTS => {
                let delay = Duration::from_secs(attempt as u64);
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => return Err(SandboxError::Interrupted),
                    _ = tokio::time::sleep(delay) => {}
                }
                let _ = error;
            }
            Err(error) => {
                return Err(SandboxError::RuntimeUnavailable {
                    detail: error.to_string(),
                });
            }
        }
    }
    Err(SandboxError::RuntimeUnavailable {
        detail: t!(crate::sandbox::strings::RUNTIME_INSTALL_FAILED).to_string(),
    })
}

async fn cleanup_stopped_sandboxes(cache_dir: &Path) {
    let mut cursor: Option<String> = None;
    let mut stale = Vec::new();
    let mut orphaned_running = Vec::new();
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
            if !handle.name().starts_with("lh-") {
                continue;
            }
            if matches!(
                handle.status_snapshot(),
                SandboxStatus::Created | SandboxStatus::Stopped | SandboxStatus::Crashed
            ) {
                stale.push(handle);
            } else if super::session_sandbox::is_pid_tagged_sandbox_name(handle.name())
                && let Some(lock) = super::session_sandbox::SandboxInstanceLock::try_acquire(
                    cache_dir,
                    handle.name(),
                )
            {
                orphaned_running.push((handle, lock));
            }
        }
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    for handle in stale {
        let name = handle.name().to_owned();
        let _ = Box::pin(handle.remove()).await;
        super::session_sandbox::remove_sandbox_lock_file(cache_dir, &name);
    }
    for (handle, lock) in orphaned_running {
        let _ = Box::pin(handle.destroy()).await;
        drop(lock);
    }
}
