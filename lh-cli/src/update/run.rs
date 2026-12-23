use std::{
    io::{IsTerminal, Write},
    path::Path,
    time::{Duration, Instant},
};

use lh_core::user_data_directory;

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
        directory_size_bytes, remove_executable, remove_user_data_directory,
        replace_executable_from_staged, resolve_target_executable,
    },
    strings::{
        CHECKING_LATEST, CHECKING_TAG, DOWNLOADING, DOWNLOADING_WITH_SIZE, ERR_NO_PARENT,
        EXTENSION_REFRESH_SKIPPED, STAGE_REFRESH, STAGE_REPLACE, STAGE_VERIFY,
    },
    types::{
        UninstallOptions, UninstallOutcome, UpdateError, UpdateOptions, UpdateOutcome,
        current_variant, current_version,
    },
};

const PROGRESS_REDRAW_INTERVAL: Duration = Duration::from_millis(50);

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
    let stderr_is_tty = std::io::stderr().is_terminal();
    let stderr_styled = cli_ui::colors_enabled(stderr_is_tty);
    let stdout_styled = cli_ui::colors_enabled(std::io::stdout().is_terminal());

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
    eprintln!(
        "{}",
        cli_ui::format_stage(1, total_stages, &check_label, stderr_styled)
    );
    let metadata = match requested_tag.as_deref() {
        Some(tag) => {
            client
                .fetch_tag_release_metadata(&endpoints.tag_metadata_url(tag))
                .await?
        }
        None => {
            client
                .fetch_latest_release_metadata(&endpoints.releases_url())
                .await?
        }
    };
    let target_tag = validate_tag(&metadata.tag_name)?;
    let current_tag = current_version().to_owned();
    let binary_path = resolve_target_executable()?;
    let user_data_dir = user_data_directory(home);

    let already_current = if requested_tag.is_some() {
        same_release(current_version(), &target_tag)
    } else {
        is_up_to_date(current_version(), &target_tag)
    };
    if options.check_only || already_current {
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
            match crate::ext::reconcile_official_extensions(home) {
                Ok(report) => {
                    if let Some(summary) =
                        crate::ext::format_official_sync_summary(&report, stdout_styled, false)
                    {
                        output.push('\n');
                        output.push_str(&summary);
                    }
                }
                Err(error) => {
                    let note = t!(EXTENSION_REFRESH_SKIPPED, error = error.as_str()).to_string();
                    output.push('\n');
                    output.push_str(&cli_ui::format_warn(&note, stdout_styled));
                }
            }
            if let Some(note) = ensure_sandbox_after_update(
                &outcome.binary_path,
                stdout_styled,
                stderr_styled,
                None,
            ) {
                output.push('\n');
                output.push_str(&note);
            }
        }
        return Ok(output);
    }

    let asset = asset_name(variant, target);
    let checksums_text = client
        .fetch_checksums(&endpoints.checksums_url(&target_tag))
        .await?;
    let expected_sha256 = find_expected_checksum(&checksums_text, &asset)?;

    let parent = binary_path.parent().ok_or_else(|| {
        UpdateError::Replace(
            t!(ERR_NO_PARENT, path = binary_path.display().to_string()).to_string(),
        )
    })?;
    std::fs::create_dir_all(parent).map_err(|error| UpdateError::Replace(error.to_string()))?;
    let archive_path = parent.join(format!(".lh.archive.{}.tmp", std::process::id()));
    let staged_path = parent.join(format!(".lh.update.{}.tmp", std::process::id()));

    let mut announced = false;
    let mut printed_progress = false;
    let mut last_draw: Option<Instant> = None;
    let download_result = client
        .download_archive_to_file(
            &endpoints.asset_url(&target_tag, &asset),
            &archive_path,
            &mut |downloaded, total| {
                if !announced {
                    announced = true;
                    let label = match total {
                        Some(bytes) => t!(
                            DOWNLOADING_WITH_SIZE,
                            tag = target_tag.as_str(),
                            variant = variant.as_str(),
                            size = cli_ui::format_bytes(bytes)
                        )
                        .to_string(),
                        None => t!(
                            DOWNLOADING,
                            tag = target_tag.as_str(),
                            variant = variant.as_str()
                        )
                        .to_string(),
                    };
                    eprintln!(
                        "{}",
                        cli_ui::format_stage(2, total_stages, &label, stderr_styled)
                    );
                }
                if !stderr_is_tty {
                    return;
                }
                let finished = total.is_some_and(|total_bytes| downloaded >= total_bytes);
                let due =
                    last_draw.is_none_or(|previous| previous.elapsed() >= PROGRESS_REDRAW_INTERVAL);
                if finished || due {
                    let bar = cli_ui::format_progress_bar(downloaded, total, 24, stderr_styled);
                    if stderr_styled {
                        eprint!("\r\x1b[K  {bar}");
                    } else {
                        eprint!("\r  {bar}   ");
                    }
                    let _ = std::io::stderr().flush();
                    printed_progress = true;
                    last_draw = Some(Instant::now());
                }
            },
        )
        .await;
    if printed_progress {
        eprintln!();
    }
    let actual_sha256 = match download_result {
        Ok(digest) => digest,
        Err(error) => {
            let _ = std::fs::remove_file(&archive_path);
            return Err(error);
        }
    };

    eprintln!(
        "{}",
        cli_ui::format_stage(3, total_stages, t!(STAGE_VERIFY).as_ref(), stderr_styled)
    );
    if actual_sha256 != expected_sha256.to_ascii_lowercase() {
        let _ = std::fs::remove_file(&archive_path);
        return Err(UpdateError::ChecksumMismatch {
            asset,
            expected: expected_sha256.to_ascii_lowercase(),
            actual: actual_sha256,
        });
    }

    eprintln!(
        "{}",
        cli_ui::format_stage(4, total_stages, t!(STAGE_REPLACE).as_ref(), stderr_styled)
    );
    let extract_result = extract_binary_to_file(
        &archive_path,
        target.format,
        target.binary_name,
        &staged_path,
    );
    let _ = std::fs::remove_file(&archive_path);
    if let Err(error) = extract_result {
        let _ = std::fs::remove_file(&staged_path);
        return Err(error);
    }
    replace_executable_from_staged(&binary_path, &staged_path)?;

    eprintln!(
        "{}",
        cli_ui::format_stage(5, total_stages, t!(STAGE_REFRESH).as_ref(), stderr_styled)
    );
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
            let sync_stdout = String::from_utf8_lossy(&result.stdout);
            let trimmed = sync_stdout.trim();
            if !trimmed.is_empty() {
                output.push('\n');
                output.push_str(trimmed);
            }
        }
        Ok(_) | Err(_) => {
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
        stderr_styled,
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
    stderr_styled: bool,
    stage: Option<(usize, usize)>,
) -> Option<String> {
    if std::env::var("LH_SKIP_SANDBOX_SETUP").ok().as_deref() == Some("1") {
        return None;
    }
    if let Some((step, total)) = stage {
        eprintln!(
            "{}",
            cli_ui::format_stage(
                step,
                total,
                t!("cli.sandbox_ensuring").as_ref(),
                stderr_styled
            )
        );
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
    _stderr_styled: bool,
    _stage: Option<(usize, usize)>,
) -> Option<String> {
    None
}

pub fn run_uninstall(options: &UninstallOptions, home: &Path) -> Result<String, UpdateError> {
    let binary_path = resolve_target_executable()?;
    let roots = lh_core::user_state_roots(home);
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
    remove_executable(&binary_path)?;
    let removed_cache = remove_user_data_directory(&cache_dir)?;
    let removed_user_data = if purge {
        let data_removed = remove_user_data_directory(&user_data_dir)?;
        let config_removed = remove_user_data_directory(&config_dir)?;
        let state_removed = remove_user_data_directory(&state_dir)?;
        data_removed || config_removed || state_removed
    } else {
        false
    };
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
