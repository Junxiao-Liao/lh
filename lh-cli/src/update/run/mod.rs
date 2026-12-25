mod refresh;
mod uninstall;

use std::{fs, io::IsTerminal, path::Path};

use lh_core::api::project_state::{StagingDirectory, user_data_directory, user_staging_directory};
use rust_i18n::t;
use tokio_util::sync::CancellationToken;

use self::refresh::{finish_up_to_date, refresh_after_install};
pub use self::uninstall::run_uninstall;
use crate::{
    cli_ui,
    interrupt::cancel_on_interrupt,
    update::{
        archive::extract_binary_to_file,
        fetch::UpdateHttpClient,
        plan::{
            ReleaseEndpoints, asset_name, find_expected_checksum, is_up_to_date, platform_target,
            same_release, validate_tag,
        },
        replace::{replace_executable_from_staged, resolve_target_executable},
        strings::{
            CHECKED_RELEASE, CHECKING_LATEST, CHECKING_TAG, DOWNLOADED, DOWNLOADED_WITH_SIZE,
            DOWNLOADING, STAGE_REPLACE, STAGE_REPLACE_DONE, STAGE_VERIFY, STAGE_VERIFY_DONE,
        },
        types::{UpdateError, UpdateOptions, UpdateOutcome, current_variant, current_version},
    },
};

pub fn run_update(options: &UpdateOptions, home: &Path) -> Result<String, UpdateError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| UpdateError::Download(error.to_string()))?;
    let cancel = cancel_on_interrupt();
    runtime.block_on(run_update_async(options, home, &cancel))
}

async fn unless_interrupted<T>(
    cancel: &CancellationToken,
    work: impl Future<Output = Result<T, UpdateError>>,
) -> Result<T, UpdateError> {
    tokio::select! {
        biased;
        () = cancel.cancelled() => Err(UpdateError::UpdateInterrupted),
        result = work => result,
    }
}

fn fail_if_interrupted(cancel: &CancellationToken) -> Result<(), UpdateError> {
    if cancel.is_cancelled() {
        return Err(UpdateError::UpdateInterrupted);
    }
    Ok(())
}

async fn run_update_async(
    options: &UpdateOptions,
    home: &Path,
    cancel: &CancellationToken,
) -> Result<String, UpdateError> {
    let client = UpdateHttpClient::new()?;
    let variant = current_variant();
    let target = platform_target(std::env::consts::OS, std::env::consts::ARCH)?;
    let endpoints = ReleaseEndpoints::resolve(
        std::env::var("LH_GITHUB_REPO").ok().as_deref(),
        std::env::var("LH_RELEASE_API_URL").ok().as_deref(),
        std::env::var("LH_RELEASE_DOWNLOAD_URL").ok().as_deref(),
    );
    let stdout_styled = cli_ui::colors_enabled(std::io::stdout().is_terminal());
    let status = cli_ui::CliStatusBar::stderr();

    let requested_tag = match &options.version {
        Some(raw) => Some(validate_tag(raw)?),
        None => None,
    };
    let check_label = match requested_tag.as_deref() {
        Some(tag) => t!(CHECKING_TAG, tag = tag).to_string(),
        None => t!(CHECKING_LATEST).to_string(),
    };
    let total_stages = if options.check_only {
        1
    } else if cfg!(feature = "bundled") {
        6
    } else {
        5
    };
    status.start_spinner(1, total_stages, &check_label);
    let ctx = UpdateRunCtx {
        client: &client,
        endpoints: &endpoints,
        status: &status,
        total_stages,
        variant,
        target,
        cancel,
    };
    let (target_tag, binary_path) = unless_interrupted(
        cancel,
        resolve_release_target(&ctx, requested_tag.as_deref(), &check_label),
    )
    .await?;
    let current_tag = current_version().to_owned();
    let user_data_dir = user_data_directory(home);

    let already_current = if requested_tag.is_some() {
        same_release(current_version(), &target_tag)
    } else {
        is_up_to_date(current_version(), &target_tag)
    };
    if options.check_only || already_current {
        status.finish_ok(
            1,
            total_stages,
            t!(CHECKED_RELEASE, tag = target_tag.as_str()).as_ref(),
        );
        let outcome = UpdateOutcome {
            current_tag,
            target_tag,
            variant,
            binary_path,
            updated: false,
            check_only: options.check_only,
        };
        return Ok(finish_up_to_date(
            &ctx,
            options,
            home,
            &outcome,
            &user_data_dir,
            stdout_styled,
        ));
    }

    install_release(&ctx, home, &target_tag, &binary_path, &check_label).await?;

    let outcome = UpdateOutcome {
        current_tag,
        target_tag,
        variant,
        binary_path,
        updated: true,
        check_only: false,
    };
    Ok(refresh_after_install(
        &ctx,
        &outcome,
        &user_data_dir,
        stdout_styled,
    ))
}

struct UpdateRunCtx<'a> {
    client: &'a UpdateHttpClient,
    endpoints: &'a ReleaseEndpoints,
    status: &'a cli_ui::CliStatusBar,
    total_stages: usize,
    variant: crate::update::types::ReleaseVariant,
    target: crate::update::plan::PlatformTarget,
    cancel: &'a CancellationToken,
}

async fn install_release(
    ctx: &UpdateRunCtx<'_>,
    home: &Path,
    target_tag: &str,
    binary_path: &Path,
    check_label: &str,
) -> Result<(), UpdateError> {
    let asset = asset_name(ctx.variant, ctx.target);
    let expected_sha256 = unless_interrupted(
        ctx.cancel,
        fetch_expected_checksum(ctx, target_tag, &asset, check_label),
    )
    .await?;
    ctx.status.finish_ok(
        1,
        ctx.total_stages,
        t!(CHECKED_RELEASE, tag = target_tag).as_ref(),
    );

    let staging = StagingDirectory::create(&user_staging_directory(home))
        .map_err(|error| UpdateError::Replace(error.to_string()))?;
    let archive_path = staging.path().join("archive.tmp");
    let staged_path = staging.path().join(ctx.target.binary_name);
    let actual_sha256 = unless_interrupted(
        ctx.cancel,
        download_release_archive(ctx, target_tag, &asset, &archive_path),
    )
    .await?;
    verify_and_install_archive(
        ctx,
        &archive_path,
        &staged_path,
        binary_path,
        &asset,
        (&expected_sha256, &actual_sha256),
    )
}

async fn resolve_release_target(
    ctx: &UpdateRunCtx<'_>,
    requested_tag: Option<&str>,
    check_label: &str,
) -> Result<(String, std::path::PathBuf), UpdateError> {
    let metadata_result = match requested_tag {
        Some(tag) => {
            ctx.client
                .fetch_tag_release_metadata(&ctx.endpoints.tag_metadata_url(tag))
                .await
        }
        None => {
            ctx.client
                .fetch_latest_release_metadata(&ctx.endpoints.releases_url())
                .await
        }
    };
    let metadata = match metadata_result {
        Ok(metadata) => metadata,
        Err(error) => {
            ctx.status.finish_err(1, ctx.total_stages, check_label);
            return Err(error);
        }
    };
    let target_tag = match validate_tag(&metadata.tag_name) {
        Ok(tag) => tag,
        Err(error) => {
            ctx.status.finish_err(1, ctx.total_stages, check_label);
            return Err(error);
        }
    };
    let binary_path = match resolve_target_executable() {
        Ok(path) => path,
        Err(error) => {
            ctx.status.finish_err(1, ctx.total_stages, check_label);
            return Err(error);
        }
    };
    Ok((target_tag, binary_path))
}

async fn fetch_expected_checksum(
    ctx: &UpdateRunCtx<'_>,
    target_tag: &str,
    asset: &str,
    check_label: &str,
) -> Result<String, UpdateError> {
    let checksums_text = match ctx
        .client
        .fetch_checksums(&ctx.endpoints.checksums_url(target_tag))
        .await
    {
        Ok(text) => text,
        Err(error) => {
            ctx.status.finish_err(1, ctx.total_stages, check_label);
            return Err(error);
        }
    };
    match find_expected_checksum(&checksums_text, asset) {
        Ok(sum) => Ok(sum),
        Err(error) => {
            ctx.status.finish_err(1, ctx.total_stages, check_label);
            Err(error)
        }
    }
}

async fn download_release_archive(
    ctx: &UpdateRunCtx<'_>,
    target_tag: &str,
    asset: &str,
    archive_path: &Path,
) -> Result<String, UpdateError> {
    let variant = ctx.variant;
    let download_label = t!(DOWNLOADING, tag = target_tag, variant = variant.as_str()).to_string();
    ctx.status
        .start_bytes(2, ctx.total_stages, &download_label, None);
    let mut final_downloaded: u64 = 0;
    let mut final_total: Option<u64> = None;
    let asset_url = ctx.endpoints.asset_url(target_tag, asset);
    let download_result = ctx
        .client
        .download_archive_to_file(&asset_url, archive_path, &mut |downloaded, total| {
            final_downloaded = downloaded;
            final_total = total;
            ctx.status.set_bytes(downloaded, total);
        })
        .await;
    match download_result {
        Ok(digest) => {
            let size_bytes = final_total.unwrap_or(final_downloaded);
            let done_label = if size_bytes > 0 {
                t!(
                    DOWNLOADED_WITH_SIZE,
                    tag = target_tag,
                    variant = variant.as_str(),
                    size = cli_ui::format_bytes(size_bytes)
                )
                .to_string()
            } else {
                t!(DOWNLOADED, tag = target_tag, variant = variant.as_str()).to_string()
            };
            ctx.status.finish_ok(2, ctx.total_stages, &done_label);
            Ok(digest)
        }
        Err(error) => {
            let _ = fs::remove_file(archive_path);
            ctx.status.finish_err(2, ctx.total_stages, &download_label);
            Err(error)
        }
    }
}

fn verify_and_install_archive(
    ctx: &UpdateRunCtx<'_>,
    archive_path: &Path,
    staged_path: &Path,
    binary_path: &Path,
    asset: &str,
    digests: (&str, &str),
) -> Result<(), UpdateError> {
    let (expected_sha256, actual_sha256) = digests;
    ctx.status
        .start_spinner(3, ctx.total_stages, t!(STAGE_VERIFY).as_ref());
    let expected_lower = expected_sha256.to_ascii_lowercase();
    if actual_sha256 != expected_lower {
        let _ = fs::remove_file(archive_path);
        ctx.status
            .finish_err(3, ctx.total_stages, t!(STAGE_VERIFY).as_ref());
        return Err(UpdateError::ChecksumMismatch {
            asset: asset.to_owned(),
            expected: expected_lower,
            actual: actual_sha256.to_owned(),
        });
    }
    ctx.status
        .finish_ok(3, ctx.total_stages, t!(STAGE_VERIFY_DONE).as_ref());

    fail_if_interrupted(ctx.cancel)?;
    ctx.status
        .start_spinner(4, ctx.total_stages, t!(STAGE_REPLACE).as_ref());
    let extract_result = extract_binary_to_file(
        archive_path,
        ctx.target.format,
        ctx.target.binary_name,
        staged_path,
    );
    let _ = fs::remove_file(archive_path);
    if let Err(error) = extract_result {
        let _ = fs::remove_file(staged_path);
        ctx.status
            .finish_err(4, ctx.total_stages, t!(STAGE_REPLACE).as_ref());
        return Err(error);
    }
    fail_if_interrupted(ctx.cancel)?;
    if let Err(error) = replace_executable_from_staged(binary_path, staged_path) {
        ctx.status
            .finish_err(4, ctx.total_stages, t!(STAGE_REPLACE).as_ref());
        return Err(error);
    }
    ctx.status
        .finish_ok(4, ctx.total_stages, t!(STAGE_REPLACE_DONE).as_ref());
    Ok(())
}
