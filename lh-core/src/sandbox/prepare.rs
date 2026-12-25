use rust_i18n::t;
use std::{path::Path, time::Duration};

use microsandbox::{Image, Sandbox};
use tokio_util::sync::CancellationToken;

use super::{
    error::SandboxError,
    progress::{STRUCTURED_PROGRESS_INTERVAL, SandboxProgress, SandboxProgressStage},
    runtime::{ensure_backend, runtime_already_installed},
    session_sandbox::{SandboxInstanceLock, create_with_cancellation},
};

const IMAGE_PULL_ATTEMPTS: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandboxSetupReport {
    pub runtime_installed_now: bool,
    pub image: String,
    pub image_pulled_now: bool,
    pub kvm_available: bool,
}

pub fn kvm_accessible() -> bool {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/kvm")
        .is_ok()
}

pub async fn setup_sandbox(
    cache_dir: &Path,
    image: &str,
    cancel: &CancellationToken,
    on_progress: &(dyn Fn(&SandboxProgress) + Send + Sync),
) -> Result<SandboxSetupReport, SandboxError> {
    if cancel.is_cancelled() {
        return Err(SandboxError::Interrupted);
    }
    let _cache_in_use =
        SandboxInstanceLock::try_acquire(cache_dir, &format!("lh-setup-{}", std::process::id()));
    let kvm_available = kvm_accessible();
    let had_runtime = Box::pin(runtime_already_installed(cache_dir)).await;
    on_progress(&SandboxProgress::status(
        SandboxProgressStage::CheckingRuntime,
        t!(crate::sandbox::strings::PROGRESS_CHECKING_RUNTIME).to_string(),
    ));
    Box::pin(ensure_backend(cache_dir, cancel, on_progress)).await?;
    let runtime_installed_now = !had_runtime;

    on_progress(&SandboxProgress::status(
        SandboxProgressStage::ResolvingImage,
        t!(crate::sandbox::strings::PROGRESS_CHECKING_IMAGE).to_string(),
    ));
    if Box::pin(Image::get(image)).await.is_ok() {
        return Ok(SandboxSetupReport {
            runtime_installed_now,
            image: image.to_owned(),
            image_pulled_now: false,
            kvm_available,
        });
    }

    for attempt in 1..=IMAGE_PULL_ATTEMPTS {
        if cancel.is_cancelled() {
            return Err(SandboxError::Interrupted);
        }
        if attempt > 1 {
            on_progress(&SandboxProgress::status(
                SandboxProgressStage::ResolvingImage,
                t!(
                    crate::sandbox::strings::PROGRESS_RETRYING_IMAGE_PULL,
                    attempt = attempt.to_string(),
                    total = IMAGE_PULL_ATTEMPTS.to_string()
                )
                .to_string(),
            ));
        }
        let builder = Sandbox::builder("lh-setup-warmup")
            .image(image)
            .cpus(1)
            .memory(256)
            .root_disk(1024)
            .ephemeral(true)
            .replace();
        match Box::pin(create_with_cancellation(
            builder,
            cancel,
            STRUCTURED_PROGRESS_INTERVAL,
            on_progress,
        ))
        .await
        {
            Ok(sandbox) => {
                let _ = Box::pin(sandbox.destroy()).await;
                return Ok(SandboxSetupReport {
                    runtime_installed_now,
                    image: image.to_owned(),
                    image_pulled_now: true,
                    kvm_available,
                });
            }
            Err(SandboxError::Interrupted) => return Err(SandboxError::Interrupted),
            Err(error) => {
                if Box::pin(Image::get(image)).await.is_ok() {
                    return Ok(SandboxSetupReport {
                        runtime_installed_now,
                        image: image.to_owned(),
                        image_pulled_now: true,
                        kvm_available,
                    });
                }
                if attempt < IMAGE_PULL_ATTEMPTS {
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => return Err(SandboxError::Interrupted),
                        _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                    }
                    continue;
                }
                return Err(error);
            }
        }
    }

    Err(SandboxError::BootFailed {
        detail: t!(crate::sandbox::strings::IMAGE_PULL_FAILED).to_string(),
    })
}
