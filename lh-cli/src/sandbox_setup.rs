use std::path::Path;

#[cfg(feature = "bundled")]
use std::io::IsTerminal;

#[cfg(feature = "bundled")]
use lh_core::ConfigurationKey;

#[cfg(feature = "bundled")]
use crate::cli_ui;

#[cfg(feature = "bundled")]
pub fn run_sandbox_setup(image: Option<&str>, home: &Path) -> Result<String, String> {
    let resolved_image = match image {
        Some(raw) => lh_core::SandboxImageKey::parse(raw).ok_or_else(|| {
            format!(
                "invalid sandbox image {raw}: expected a non-empty image reference without whitespace"
            )
        })?,
        None => lh_core::DEFAULT_SANDBOX_IMAGE.to_owned(),
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    runtime.block_on(run_sandbox_setup_async(&resolved_image, home))
}

#[cfg(feature = "bundled")]
async fn run_sandbox_setup_async(image: &str, home: &Path) -> Result<String, String> {
    use lh_core::{kvm_accessible, sandbox_cache_directory, setup_sandbox};
    use tokio_util::sync::CancellationToken;

    let stderr_styled = cli_ui::colors_enabled(std::io::stderr().is_terminal());
    let stdout_styled = cli_ui::colors_enabled(std::io::stdout().is_terminal());
    let cache_dir = sandbox_cache_directory(home);

    if !kvm_accessible() {
        eprintln!(
            "{}",
            cli_ui::format_warn(
                "/dev/kvm is not accessible; runtime and image can be prepared, but running sandboxed commands requires /dev/kvm",
                stderr_styled
            )
        );
    }

    eprintln!(
        "{}",
        cli_ui::format_stage(
            1,
            2,
            "Ensuring microVM sandbox runtime and default image",
            stderr_styled
        )
    );

    let cancel = CancellationToken::new();
    let signal_cancel = cancel.clone();
    let signal_task = tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            signal_cancel.cancel();
        }
    });

    let report = setup_sandbox(&cache_dir, image, &cancel, &move |status| {
        eprintln!("  {status}");
    })
    .await;
    signal_task.abort();
    let report = report.map_err(|error| error.to_string())?;

    eprintln!(
        "{}",
        cli_ui::format_stage(2, 2, "Sandbox ready", stderr_styled)
    );

    let runtime_status = if report.runtime_installed_now {
        "installed"
    } else {
        "already installed"
    };
    let image_status = if report.image_pulled_now {
        "pulled"
    } else {
        "already cached"
    };
    let summary = format!(
        "sandbox ready (runtime: {runtime_status}, image: {} [{image_status}], cache: {})",
        report.image,
        cache_dir.display()
    );
    Ok(cli_ui::format_ok(&summary, stdout_styled))
}

#[cfg(not(feature = "bundled"))]
pub fn run_sandbox_setup(_image: Option<&str>, _home: &Path) -> Result<String, String> {
    Ok(
        "this lh binary was built with the slim variant (host execution without microVM sandbox)"
            .to_owned(),
    )
}
