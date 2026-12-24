mod uninstall;

use std::{fs, io::IsTerminal, path::Path};

use lh_core::api::project_state::{StagingDirectory, user_data_directory, user_staging_directory};
use rust_i18n::t;

pub use self::uninstall::run_uninstall;
use crate::{
    cli_ui,
    update::{
        archive::extract_binary_to_file,
        fetch::UpdateHttpClient,
        plan::{
            ReleaseEndpoints, asset_name, find_expected_checksum, format_update_outcome,
            is_up_to_date, platform_target, same_release, validate_tag,
        },
        replace::{replace_executable_from_staged, resolve_target_executable},
        strings::{
            CHECKED_RELEASE, CHECKING_LATEST, CHECKING_TAG, DOWNLOADED, DOWNLOADED_WITH_SIZE,
            DOWNLOADING, EXTENSION_REFRESH_SKIPPED, STAGE_REFRESH, STAGE_REFRESH_DONE,
            STAGE_REFRESH_SKIPPED, STAGE_REPLACE, STAGE_REPLACE_DONE, STAGE_VERIFY,
            STAGE_VERIFY_DONE,
        },
        types::{UpdateError, UpdateOptions, UpdateOutcome, current_variant, current_version},
    },
};

pub fn run_update(options: &UpdateOptions, home: &Path) -> Result<String, UpdateError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| UpdateError::Download(error.to_string()))?;
    runtime.block_on(run_update_async(options, home))
}

async fn run_update_async(options: &UpdateOptions, home: &Path) -> Result<String, UpdateError> {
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
    };
    let (target_tag, binary_path) =
        resolve_release_target(&ctx, requested_tag.as_deref(), &check_label).await?;
    let current_tag = current_version().to_owned();
    let user_data_dir = user_data_directory(home);
    let checked_label = t!(CHECKED_RELEASE, tag = target_tag.as_str()).to_string();

    let already_current = if requested_tag.is_some() {
        same_release(current_version(), &target_tag)
    } else {
        is_up_to_date(current_version(), &target_tag)
    };
    if options.check_only || already_current {
        status.finish_ok(1, total_stages, &checked_label);
        let outcome = UpdateOutcome {
            current_tag,
            target_tag,
            variant,
            binary_path,
            updated: false,
            check_only: options.check_only,
        };
        return Ok(finish_up_to_date(
            options,
            home,
            &outcome,
            &user_data_dir,
            stdout_styled,
            &status,
        ));
    }

    let asset = asset_name(variant, target);
    let expected_sha256 = fetch_expected_checksum(&ctx, &target_tag, &asset, &check_label).await?;
    status.finish_ok(1, total_stages, &checked_label);

    let staging_root = user_staging_directory(home);
    let _staging = StagingDirectory::create(&staging_root)
        .map_err(|error| UpdateError::Replace(error.to_string()))?;
    let archive_path = _staging.path().join("archive.tmp");
    let staged_path = _staging.path().join(target.binary_name);

    let actual_sha256 = download_release_archive(&ctx, &target_tag, &asset, &archive_path).await?;
    verify_and_install_archive(
        &ctx,
        &archive_path,
        &staged_path,
        &binary_path,
        &asset,
        (&expected_sha256, &actual_sha256),
    )?;

    let outcome = UpdateOutcome {
        current_tag,
        target_tag,
        variant,
        binary_path: binary_path.clone(),
        updated: true,
        check_only: false,
    };
    Ok(refresh_after_install(
        &outcome,
        &user_data_dir,
        stdout_styled,
        &status,
        total_stages,
    ))
}

struct UpdateRunCtx<'a> {
    client: &'a UpdateHttpClient,
    endpoints: &'a ReleaseEndpoints,
    status: &'a cli_ui::CliStatusBar,
    total_stages: usize,
    variant: crate::update::types::ReleaseVariant,
    target: crate::update::plan::PlatformTarget,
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

fn finish_up_to_date(
    options: &UpdateOptions,
    home: &Path,
    outcome: &UpdateOutcome,
    user_data_dir: &Path,
    stdout_styled: bool,
    status: &cli_ui::CliStatusBar,
) -> String {
    let mut output = format_update_outcome(outcome, user_data_dir, stdout_styled);
    if options.check_only {
        return output;
    }
    let official_total = crate::ext::OFFICIAL_EXTENSIONS.len() as u64;
    status.start_items(0, 0, t!(STAGE_REFRESH).as_ref(), official_total);
    match crate::ext::reconcile_official_extensions_with_progress(
        home,
        &mut |current, total_count, name| {
            let detail = t!(
                crate::ext::strings::PROGRESS_OFFICIAL_ITEM,
                current = current.to_string(),
                total = total_count.to_string(),
                name = name
            )
            .to_string();
            status.set_item_progress(current as u64, total_count as u64, &detail);
        },
    ) {
        Ok(report) => {
            status.finish_ok(0, 0, t!(STAGE_REFRESH_DONE).as_ref());
            if let Some(summary) =
                crate::ext::format_official_sync_summary(&report, stdout_styled, false)
            {
                output.push('\n');
                output.push_str(&summary);
            }
        }
        Err(error) => {
            status.finish_warn(0, 0, t!(STAGE_REFRESH_SKIPPED).as_ref());
            let note = t!(EXTENSION_REFRESH_SKIPPED, error = error.as_str()).to_string();
            output.push('\n');
            output.push_str(&cli_ui::format_warn(&note, stdout_styled));
        }
    }
    if let Some(note) =
        ensure_sandbox_after_update(&outcome.binary_path, stdout_styled, status, None)
    {
        output.push('\n');
        output.push_str(&note);
    }
    output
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
    if let Err(error) = replace_executable_from_staged(binary_path, staged_path) {
        ctx.status
            .finish_err(4, ctx.total_stages, t!(STAGE_REPLACE).as_ref());
        return Err(error);
    }
    ctx.status
        .finish_ok(4, ctx.total_stages, t!(STAGE_REPLACE_DONE).as_ref());
    Ok(())
}

fn refresh_after_install(
    outcome: &UpdateOutcome,
    user_data_dir: &Path,
    stdout_styled: bool,
    status: &cli_ui::CliStatusBar,
    total_stages: usize,
) -> String {
    status.start_spinner(5, total_stages, t!(STAGE_REFRESH).as_ref());
    let mut output = format_update_outcome(outcome, user_data_dir, stdout_styled);
    let mut sync_command = std::process::Command::new(&outcome.binary_path);
    sync_command.args(["ext", "sync", "--official"]);
    if !stdout_styled {
        sync_command.env("NO_COLOR", "1");
    }
    match sync_command.output() {
        Ok(result) if result.status.success() => {
            status.finish_ok(5, total_stages, t!(STAGE_REFRESH_DONE).as_ref());
            let sync_stdout = String::from_utf8_lossy(&result.stdout);
            let trimmed = sync_stdout.trim();
            if !trimmed.is_empty() {
                output.push('\n');
                output.push_str(trimmed);
            }
        }
        Ok(_) | Err(_) => {
            status.finish_warn(5, total_stages, t!(STAGE_REFRESH_SKIPPED).as_ref());
            output.push('\n');
            output.push_str(&cli_ui::format_note(
                t!("update.extension_refresh_next_startup").as_ref(),
                stdout_styled,
            ));
        }
    }
    if let Some(note) = ensure_sandbox_after_update(
        &outcome.binary_path,
        stdout_styled,
        status,
        Some((6, total_stages)),
    ) {
        output.push('\n');
        output.push_str(&note);
    }
    output
}

#[cfg(feature = "bundled")]
fn ensure_sandbox_after_update(
    binary_path: &Path,
    stdout_styled: bool,
    status: &cli_ui::CliStatusBar,
    stage: Option<(usize, usize)>,
) -> Option<String> {
    if std::env::var("LH_SKIP_SANDBOX_SETUP").ok().as_deref() == Some("1") {
        return None;
    }
    if let Some((step, total)) = stage {
        status.announce_stage(step, total, t!("cli.sandbox_ensuring").as_ref());
    }
    let mut command = std::process::Command::new(binary_path);
    command
        .args(["sandbox", "setup"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::inherit());
    if !stdout_styled {
        command.env("NO_COLOR", "1");
    }
    match command.output() {
        Ok(result) if result.status.success() => {
            let text = String::from_utf8_lossy(&result.stdout);
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
        Ok(_) | Err(_) => Some(cli_ui::format_warn(
            t!("cli.sandbox_setup_skipped").as_ref(),
            stdout_styled,
        )),
    }
}

#[cfg(not(feature = "bundled"))]
fn ensure_sandbox_after_update(
    _binary_path: &Path,
    _stdout_styled: bool,
    _status: &cli_ui::CliStatusBar,
    _stage: Option<(usize, usize)>,
) -> Option<String> {
    None
}
