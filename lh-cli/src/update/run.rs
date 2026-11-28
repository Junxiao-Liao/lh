use std::{
    io::{IsTerminal, Write},
    path::Path,
};

use lh_core::user_data_directory;

use super::{
    archive::extract_binary,
    fetch::{fetch_archive, fetch_checksums, fetch_release_metadata},
    plan::{
        ReleaseEndpoints, asset_name, current_release_tag, find_expected_checksum,
        format_uninstall_outcome, format_update_outcome, is_up_to_date, normalize_tag,
        platform_target, same_release, verify_sha256,
    },
    replace::{remove_executable, replace_executable, resolve_target_executable},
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
        Some(raw) => Some(normalize_tag(raw)?),
        None => None,
    };
    let metadata = fetch_release_metadata(&endpoints.metadata_url(requested_tag.as_deref()))?;
    let target_tag = normalize_tag(&metadata.tag_name)?;
    let current_tag = current_release_tag(current_version());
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
    if !options.yes && std::io::stdin().is_terminal() && std::io::stderr().is_terminal() {
        eprint!("Remove {}? [y/N] ", binary_path.display());
        let _ = std::io::stderr().flush();
        let mut response = String::new();
        if std::io::stdin().read_line(&mut response).is_ok() {
            let trimmed = response.trim().to_ascii_lowercase();
            if !matches!(trimmed.as_str(), "y" | "yes") {
                return Ok("uninstall canceled; binary unchanged".to_owned());
            }
        }
    }
    remove_executable(&binary_path)?;
    let outcome = UninstallOutcome {
        removed_binary: binary_path,
        preserved_user_data: user_data_directory(home),
    };
    Ok(format_uninstall_outcome(&outcome))
}
