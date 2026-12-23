use std::path::Path;

#[cfg(feature = "bundled")]
use std::io::IsTerminal;

#[cfg(feature = "bundled")]
use lh_core::api::config::ConfigurationKey;

#[cfg(feature = "bundled")]
use crate::cli_ui;

#[cfg(feature = "bundled")]
pub fn run_sandbox_setup(image: Option<&str>, home: &Path) -> Result<String, String> {
    let resolved_image = match image {
        Some(raw) => lh_core::api::sandbox::SandboxImageKey::parse(raw)
            .ok_or_else(|| rust_i18n::t!("cli.sandbox_invalid_image", image = raw).to_string())?,
        None => lh_core::api::sandbox::DEFAULT_SANDBOX_IMAGE.to_owned(),
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    runtime.block_on(run_sandbox_setup_async(&resolved_image, home))
}

#[cfg(feature = "bundled")]
async fn run_sandbox_setup_async(image: &str, home: &Path) -> Result<String, String> {
    use lh_core::api::project_state::sandbox_cache_directory;
    use lh_core::api::sandbox::{SandboxProgress, SandboxProgressStage, kvm_accessible, setup_sandbox};
    use std::sync::Mutex;
    use tokio_util::sync::CancellationToken;

    let stderr_styled = cli_ui::colors_enabled(std::io::stderr().is_terminal());
    let stdout_styled = cli_ui::colors_enabled(std::io::stdout().is_terminal());
    let cache_dir = sandbox_cache_directory(home);

    if !kvm_accessible() {
        eprintln!(
            "{}",
            cli_ui::format_warn(
                rust_i18n::t!("cli.sandbox_kvm_inaccessible").as_ref(),
                stderr_styled
            )
        );
    }

    let status = cli_ui::CliStatusBar::stderr();
    let current_step = Mutex::new(1usize);
    status.start_spinner(1, 3, rust_i18n::t!("cli.sandbox_ensuring").as_ref());

    let cancel = CancellationToken::new();
    let signal_cancel = cancel.clone();
    let signal_task = tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            signal_cancel.cancel();
        }
    });

    let report = setup_sandbox(&cache_dir, image, &cancel, &|progress: &SandboxProgress| {
        let mut step = current_step
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match progress.stage {
            SandboxProgressStage::CheckingRuntime
            | SandboxProgressStage::DownloadingRuntime
            | SandboxProgressStage::RetryingRuntime => {
                *step = 1;
                if let Some(downloaded) = progress.downloaded_bytes {
                    status.set_bytes_with_label(
                        1,
                        3,
                        &progress.message,
                        downloaded,
                        progress.total_bytes,
                    );
                } else {
                    status.update_spinner(1, 3, &progress.message);
                }
            }
            SandboxProgressStage::ResolvingImage
            | SandboxProgressStage::DownloadingImage
            | SandboxProgressStage::ExtractingLayer
            | SandboxProgressStage::AssemblingImage
            | SandboxProgressStage::BootingSandbox => {
                if *step < 2 {
                    status.finish_ok(
                        1,
                        3,
                        rust_i18n::t!("cli.sandbox_stage_runtime_ready").as_ref(),
                    );
                    *step = 2;
                }
                if matches!(progress.stage, SandboxProgressStage::DownloadingImage)
                    && let Some(downloaded) = progress.downloaded_bytes
                {
                    status.set_bytes_with_label(
                        2,
                        3,
                        rust_i18n::t!("cli.sandbox_stage_pulling_image").as_ref(),
                        downloaded,
                        progress.total_bytes,
                    );
                } else {
                    status.update_spinner(2, 3, &progress.message);
                }
            }
            SandboxProgressStage::Ready => {
                if *step < 2 {
                    status.finish_ok(
                        1,
                        3,
                        rust_i18n::t!("cli.sandbox_stage_runtime_ready").as_ref(),
                    );
                }
                status.finish_ok(
                    2,
                    3,
                    rust_i18n::t!("cli.sandbox_stage_image_ready").as_ref(),
                );
                *step = 3;
            }
        }
    })
    .await;
    signal_task.abort();
    let report = match report {
        Ok(report) => report,
        Err(error) => {
            let step = *current_step
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            status.finish_err(
                step,
                3,
                rust_i18n::t!("cli.sandbox_stage_failed").as_ref(),
            );
            return Err(error.to_string());
        }
    };

    let step = *current_step
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if step < 2 {
        status.finish_ok(
            1,
            3,
            rust_i18n::t!("cli.sandbox_stage_runtime_ready").as_ref(),
        );
    }
    if step < 3 {
        status.finish_ok(
            2,
            3,
            rust_i18n::t!("cli.sandbox_stage_image_ready").as_ref(),
        );
    }
    status.finish_ok(
        3,
        3,
        rust_i18n::t!("cli.sandbox_stage_ready").as_ref(),
    );

    let runtime_status = if report.runtime_installed_now {
        rust_i18n::t!("cli.sandbox_installed").to_string()
    } else {
        rust_i18n::t!("cli.sandbox_already_installed").to_string()
    };
    let image_status = if report.image_pulled_now {
        rust_i18n::t!("cli.sandbox_pulled").to_string()
    } else {
        rust_i18n::t!("cli.sandbox_already_cached").to_string()
    };
    let summary = rust_i18n::t!(
        "cli.sandbox_ready_summary",
        runtime = runtime_status.as_str(),
        image = report.image.as_str(),
        image_status = image_status.as_str(),
        cache = cache_dir.display().to_string()
    )
    .to_string();
    Ok(cli_ui::format_ok(&summary, stdout_styled))
}

#[cfg(not(feature = "bundled"))]
pub fn run_sandbox_setup(_image: Option<&str>, _home: &Path) -> Result<String, String> {
    Ok(rust_i18n::t!("cli.sandbox_slim_variant").to_string())
}
