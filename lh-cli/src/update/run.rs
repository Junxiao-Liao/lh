use std::{
    io::{IsTerminal, Write},
    path::Path,
};

use lh_core::user_data_directory;

use super::{
    archive::extract_binary,
    fetch::{
        fetch_archive, fetch_checksums, fetch_latest_release_metadata, fetch_tag_release_metadata,
    },
    plan::{
        ReleaseEndpoints, asset_name, find_expected_checksum, format_uninstall_outcome,
        format_update_outcome, is_up_to_date, platform_target, same_release, validate_tag,
        verify_sha256,
    },
    replace::{
        remove_executable, remove_user_data_directory, replace_executable,
        resolve_target_executable,
    },
    types::{
        UninstallOptions, UninstallOutcome, UpdateError, UpdateOptions, UpdateOutcome,
        current_variant, current_version,
    },
};

pub fn run_update(options: &UpdateOptions, home: &Path) -> Result<String, UpdateError> {
    let variant = current_variant();
    let target = platform_target(std::env::consts::OS, std::env::consts::ARCH)?;
    let endpoints = ReleaseEndpoints::resolve(
        std::env::var("LH_GITHUB_REPO").ok().as_deref(),
        std::env::var("LH_RELEASE_API_URL").ok().as_deref(),
        std::env::var("LH_RELEASE_DOWNLOAD_URL").ok().as_deref(),
    );

    let requested_tag = match &options.version {
        Some(raw) => Some(validate_tag(raw)?),
        None => None,
    };
    let metadata = match requested_tag.as_deref() {
        Some(tag) => fetch_tag_release_metadata(&endpoints.tag_metadata_url(tag))?,
        None => fetch_latest_release_metadata(&endpoints.releases_url())?,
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
        return Ok(format_update_outcome(&outcome, &user_data_dir));
    }

    let asset = asset_name(variant, target);
    eprintln!("Downloading {asset} ({target_tag})...");
    let checksums_text = fetch_checksums(&endpoints.checksums_url(&target_tag))?;
    let expected_sha256 = find_expected_checksum(&checksums_text, &asset)?;
    let archive_bytes = fetch_archive(&endpoints.asset_url(&target_tag, &asset))?;
    eprintln!("Verifying SHA256 checksum ({} bytes)...", archive_bytes.len());
    verify_sha256(&archive_bytes, &expected_sha256, &asset)?;

    let binary_bytes = extract_binary(&archive_bytes, target.format, target.binary_name)?;
    replace_executable(&binary_path, &binary_bytes)?;

    let outcome = UpdateOutcome {
        current_tag,
        target_tag,
        variant,
        binary_path,
        updated: true,
        check_only: false,
    };
    Ok(format_update_outcome(&outcome, &user_data_dir))
}

pub fn run_uninstall(options: &UninstallOptions, home: &Path) -> Result<String, UpdateError> {
    let binary_path = resolve_target_executable()?;
    let user_data_dir = user_data_directory(home);
    let interactive = std::io::stdin().is_terminal() && std::io::stderr().is_terminal();
    if !options.yes
        && interactive
        && !prompt_yes_no(&format!("Remove binary {}? [y/N] ", binary_path.display()))
    {
        return Ok("uninstall canceled; binary unchanged".to_owned());
    }
    let remove_data = if options.remove_data {
        true
    } else if !options.yes && interactive && user_data_dir.exists() {
        prompt_yes_no(&format!(
            "Also remove user-space files in {} (config, credentials, extensions, cache)? [y/N] ",
            user_data_dir.display()
        ))
    } else {
        false
    };
    remove_executable(&binary_path)?;
    let removed_user_data = if remove_data {
        remove_user_data_directory(&user_data_dir)?
    } else {
        false
    };
    let outcome = UninstallOutcome {
        removed_binary: binary_path,
        user_data_directory: user_data_dir,
        removed_user_data,
    };
    Ok(format_uninstall_outcome(&outcome))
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
