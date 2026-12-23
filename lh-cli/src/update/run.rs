use std::{
    fs,
    io::{IsTerminal, Write},
    path::Path,
};

use lh_core::api::project_state::user_data_directory;

use rust_i18n::t;

use crate::cli_ui;

use super::{
    archive::extract_binary_to_file,
    fetch::UpdateHttpClient,
    plan::{
        ReleaseEndpoints, asset_name, find_expected_checksum, format_uninstall_outcome,
        format_uninstall_plan, format_update_outcome, is_up_to_date, platform_target, same_release,
        validate_tag,
    },
    replace::{
        directory_size_bytes, directory_stats, remove_directories_with_progress, remove_executable,
        replace_executable_from_staged, resolve_target_executable,
    },
    strings::{
        CHECKED_RELEASE, CHECKING_LATEST, CHECKING_TAG, DOWNLOADED, DOWNLOADED_WITH_SIZE,
        DOWNLOADING, ERR_NO_PARENT, EXTENSION_REFRESH_SKIPPED, STAGE_REFRESH, STAGE_REFRESH_DONE,
        STAGE_REFRESH_SKIPPED, STAGE_REPLACE, STAGE_REPLACE_DONE, STAGE_VERIFY, STAGE_VERIFY_DONE,
        UNINSTALL_ITEM_PROGRESS, UNINSTALL_STAGE_BINARY, UNINSTALL_STAGE_BINARY_DONE,
        UNINSTALL_STAGE_CACHE, UNINSTALL_STAGE_CACHE_ABSENT, UNINSTALL_STAGE_CACHE_DONE,
        UNINSTALL_STAGE_DATA, UNINSTALL_STAGE_DATA_ABSENT, UNINSTALL_STAGE_DATA_DONE,
        UNINSTALL_STAGE_FINALIZE_DONE,
    },
    types::{
        UninstallOptions, UninstallOutcome, UpdateError, UpdateOptions, UpdateOutcome,
        current_variant, current_version,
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
    let metadata_result = match requested_tag.as_deref() {
        Some(tag) => {
            client
                .fetch_tag_release_metadata(&endpoints.tag_metadata_url(tag))
                .await
        }
        None => {
            client
                .fetch_latest_release_metadata(&endpoints.releases_url())
                .await
        }
    };
    let metadata = match metadata_result {
        Ok(metadata) => metadata,
        Err(error) => {
            status.finish_err(1, total_stages, &check_label);
            return Err(error);
        }
    };
    let target_tag = match validate_tag(&metadata.tag_name) {
        Ok(tag) => tag,
        Err(error) => {
            status.finish_err(1, total_stages, &check_label);
            return Err(error);
        }
    };
    let current_tag = current_version().to_owned();
    let binary_path = match resolve_target_executable() {
        Ok(path) => path,
        Err(error) => {
            status.finish_err(1, total_stages, &check_label);
            return Err(error);
        }
    };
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
        let mut output = format_update_outcome(&outcome, &user_data_dir, stdout_styled);
        if !options.check_only {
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
                ensure_sandbox_after_update(&outcome.binary_path, stdout_styled, &status, None)
            {
                output.push('\n');
                output.push_str(&note);
            }
        }
        return Ok(output);
    }

    let asset = asset_name(variant, target);
    let checksums_text = match client
        .fetch_checksums(&endpoints.checksums_url(&target_tag))
        .await
    {
        Ok(text) => text,
        Err(error) => {
            status.finish_err(1, total_stages, &check_label);
            return Err(error);
        }
    };
    let expected_sha256 = match find_expected_checksum(&checksums_text, &asset) {
        Ok(sum) => sum,
        Err(error) => {
            status.finish_err(1, total_stages, &check_label);
            return Err(error);
        }
    };
    status.finish_ok(1, total_stages, &checked_label);

    let parent = binary_path.parent().ok_or_else(|| {
        UpdateError::Replace(
            t!(ERR_NO_PARENT, path = binary_path.display().to_string()).to_string(),
        )
    })?;
    fs::create_dir_all(parent).map_err(|error| UpdateError::Replace(error.to_string()))?;
    let archive_path = parent.join(format!(".lh.archive.{}.tmp", std::process::id()));
    let staged_path = parent.join(format!(".lh.update.{}.tmp", std::process::id()));

    let download_label = t!(
        DOWNLOADING,
        tag = target_tag.as_str(),
        variant = variant.as_str()
    )
    .to_string();
    status.start_bytes(2, total_stages, &download_label, None);
    let mut final_downloaded: u64 = 0;
    let mut final_total: Option<u64> = None;
    let download_result = client
        .download_archive_to_file(
            &endpoints.asset_url(&target_tag, &asset),
            &archive_path,
            &mut |downloaded, total| {
                final_downloaded = downloaded;
                final_total = total;
                status.set_bytes(downloaded, total);
            },
        )
        .await;
    let actual_sha256 = match download_result {
        Ok(digest) => {
            let size_bytes = final_total.unwrap_or(final_downloaded);
            let done_label = if size_bytes > 0 {
                t!(
                    DOWNLOADED_WITH_SIZE,
                    tag = target_tag.as_str(),
                    variant = variant.as_str(),
                    size = cli_ui::format_bytes(size_bytes)
                )
                .to_string()
            } else {
                t!(
                    DOWNLOADED,
                    tag = target_tag.as_str(),
                    variant = variant.as_str()
                )
                .to_string()
            };
            status.finish_ok(2, total_stages, &done_label);
            digest
        }
        Err(error) => {
            let _ = fs::remove_file(&archive_path);
            status.finish_err(2, total_stages, &download_label);
            return Err(error);
        }
    };

    status.start_spinner(3, total_stages, t!(STAGE_VERIFY).as_ref());
    if actual_sha256 != expected_sha256.to_ascii_lowercase() {
        let _ = fs::remove_file(&archive_path);
        status.finish_err(3, total_stages, t!(STAGE_VERIFY).as_ref());
        return Err(UpdateError::ChecksumMismatch {
            asset,
            expected: expected_sha256.to_ascii_lowercase(),
            actual: actual_sha256,
        });
    }
    status.finish_ok(3, total_stages, t!(STAGE_VERIFY_DONE).as_ref());

    status.start_spinner(4, total_stages, t!(STAGE_REPLACE).as_ref());
    let extract_result = extract_binary_to_file(
        &archive_path,
        target.format,
        target.binary_name,
        &staged_path,
    );
    let _ = fs::remove_file(&archive_path);
    if let Err(error) = extract_result {
        let _ = fs::remove_file(&staged_path);
        status.finish_err(4, total_stages, t!(STAGE_REPLACE).as_ref());
        return Err(error);
    }
    if let Err(error) = replace_executable_from_staged(&binary_path, &staged_path) {
        status.finish_err(4, total_stages, t!(STAGE_REPLACE).as_ref());
        return Err(error);
    }
    status.finish_ok(4, total_stages, t!(STAGE_REPLACE_DONE).as_ref());

    status.start_spinner(5, total_stages, t!(STAGE_REFRESH).as_ref());
    let outcome = UpdateOutcome {
        current_tag,
        target_tag,
        variant,
        binary_path: binary_path.clone(),
        updated: true,
        check_only: false,
    };
    let mut output = format_update_outcome(&outcome, &user_data_dir, stdout_styled);
    let mut sync_command = std::process::Command::new(&binary_path);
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
        &binary_path,
        stdout_styled,
        &status,
        Some((6, total_stages)),
    ) {
        output.push('\n');
        output.push_str(&note);
    }
    Ok(output)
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

pub fn run_uninstall(options: &UninstallOptions, home: &Path) -> Result<String, UpdateError> {
    let binary_path = resolve_target_executable()?;
    let roots = lh_core::api::project_state::user_state_roots(home);
    let user_data_dir = roots.data_dir().to_path_buf();
    let config_dir = roots.config_dir().to_path_buf();
    let cache_dir = roots.cache_dir().to_path_buf();
    let state_dir = roots.state_dir().to_path_buf();
    let interactive = std::io::stdin().is_terminal() && std::io::stderr().is_terminal();
    let stderr_styled = cli_ui::colors_enabled(std::io::stderr().is_terminal());
    let stdout_styled = cli_ui::colors_enabled(std::io::stdout().is_terminal());
    let user_data_bytes = user_data_dir
        .exists()
        .then(|| directory_size_bytes(&user_data_dir));

    if !options.yes && interactive {
        eprintln!(
            "{}",
            format_uninstall_plan(&binary_path, &user_data_dir, user_data_bytes, stderr_styled)
        );
        if !prompt_yes_no(
            t!(
                "update.uninstall_prompt_binary",
                path = binary_path.display().to_string()
            )
            .as_ref(),
        ) {
            return Ok(t!("update.uninstall_cancelled").to_string());
        }
    }
    let purge = if options.remove_data {
        true
    } else if !options.yes && interactive {
        match user_data_bytes {
            Some(bytes) => prompt_yes_no(
                t!(
                    "update.uninstall_prompt_data",
                    path = user_data_dir.display().to_string(),
                    size = cli_ui::format_bytes(bytes)
                )
                .as_ref(),
            ),
            None => false,
        }
    } else {
        false
    };

    let status = cli_ui::CliStatusBar::stderr();
    let total_stages = if purge { 4 } else { 3 };

    status.start_spinner(1, total_stages, t!(UNINSTALL_STAGE_BINARY).as_ref());
    if let Err(error) = remove_executable(&binary_path) {
        status.finish_err(1, total_stages, t!(UNINSTALL_STAGE_BINARY).as_ref());
        return Err(error);
    }
    status.finish_ok(1, total_stages, t!(UNINSTALL_STAGE_BINARY_DONE).as_ref());

    let removed_cache = remove_dirs_stage(
        &status,
        2,
        total_stages,
        &[cache_dir.as_path()],
        t!(UNINSTALL_STAGE_CACHE).as_ref(),
        t!(UNINSTALL_STAGE_CACHE_DONE).as_ref(),
        t!(UNINSTALL_STAGE_CACHE_ABSENT).as_ref(),
    )?;

    let removed_user_data = if purge {
        remove_dirs_stage(
            &status,
            3,
            total_stages,
            &[
                user_data_dir.as_path(),
                config_dir.as_path(),
                state_dir.as_path(),
            ],
            t!(UNINSTALL_STAGE_DATA).as_ref(),
            t!(UNINSTALL_STAGE_DATA_DONE).as_ref(),
            t!(UNINSTALL_STAGE_DATA_ABSENT).as_ref(),
        )?
    } else {
        false
    };

    status.finish_ok(
        total_stages,
        total_stages,
        t!(UNINSTALL_STAGE_FINALIZE_DONE).as_ref(),
    );

    let outcome = UninstallOutcome {
        removed_binary: binary_path,
        user_data_directory: user_data_dir,
        config_directory: config_dir,
        cache_directory: cache_dir,
        state_directory: state_dir,
        removed_user_data,
        removed_cache,
    };
    Ok(format_uninstall_outcome(&outcome, stdout_styled))
}

fn remove_dirs_stage(
    status: &cli_ui::CliStatusBar,
    step: usize,
    total_stages: usize,
    paths: &[&Path],
    active_label: &str,
    done_label: &str,
    absent_label: &str,
) -> Result<bool, UpdateError> {
    if !paths.iter().any(|path| fs::symlink_metadata(path).is_ok()) {
        status.finish_ok(step, total_stages, absent_label);
        return Ok(false);
    }
    let stats = directory_stats(paths);
    status.start_items(step, total_stages, active_label, stats.files);
    let result = remove_directories_with_progress(paths, &mut |removed| {
        let detail = t!(
            UNINSTALL_ITEM_PROGRESS,
            current = removed.files.to_string(),
            total = stats.files.to_string(),
            size = cli_ui::format_bytes(removed.bytes)
        )
        .to_string();
        status.set_item_progress(removed.files, stats.files, &detail);
    });
    match result {
        Ok(removed_any) => {
            status.finish_ok(step, total_stages, done_label);
            Ok(removed_any)
        }
        Err(error) => {
            status.finish_err(step, total_stages, active_label);
            Err(error)
        }
    }
}

fn prompt_yes_no(prompt: &str) -> bool {
    eprint!("{prompt}");
    let _ = std::io::stderr().flush();
    let mut response = String::new();
    if std::io::stdin().read_line(&mut response).is_ok() {
        matches!(response.trim().to_ascii_lowercase().as_str(), "y" | "yes")
    } else {
        false
    }
}
