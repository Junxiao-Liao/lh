mod hash;
mod install;
mod state;

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use rust_i18n::t;
use tokio_util::sync::CancellationToken;

pub use self::install::install_official;
use self::{
    hash::{installed_content_hash, official_content_hash},
    install::replace_extension_directory,
    state::{read_official_state, set_record, write_official_state},
};
use crate::{
    cli_ui,
    command_failure::CommandFailure,
    ext::{
        official_catalog::{OFFICIAL_EXTENSIONS, is_legacy_hash},
        strings::{
            OFFICIAL_INSTALLED_MANY, OFFICIAL_INTERRUPTED, OFFICIAL_SKIPPED_MODIFIED,
            OFFICIAL_UP_TO_DATE, OFFICIAL_UPDATED_MANY,
        },
    },
};

const LOCK_RETRY_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OfficialSyncReport {
    pub installed: Vec<&'static str>,
    pub updated: Vec<&'static str>,
    pub skipped_modified: Vec<&'static str>,
}

impl OfficialSyncReport {
    pub fn is_empty(&self) -> bool {
        self.installed.is_empty() && self.updated.is_empty() && self.skipped_modified.is_empty()
    }
}

pub fn ensure_auto_installed(home: &Path) -> Result<OfficialSyncReport, String> {
    let roots = lh_core::api::project_state::user_state_roots(home);
    let sentinel = roots.official_extensions_state_file();
    let extensions_dir = roots.global_extensions_dir();
    let version = crate::update::current_version();
    let (state, was_legacy_format, file_exists) = read_official_state(&sentinel);
    if file_exists
        && !was_legacy_format
        && extensions_dir.is_dir()
        && state.synced_version.as_deref() == Some(version)
        && OFFICIAL_EXTENSIONS.iter().all(|ext| {
            state.extensions.get(ext.name).is_some_and(|record| {
                record.version == version
                    && record
                        .content_hash
                        .as_deref()
                        .is_none_or(|hash| hash == official_content_hash(ext))
            })
        })
    {
        return Ok(OfficialSyncReport::default());
    }
    reconcile_official_extensions(home)
}

pub fn reconcile_official_extensions(home: &Path) -> Result<OfficialSyncReport, String> {
    reconcile_official_extensions_with_progress(home, &CancellationToken::new(), &mut |_, _, _| {})
        .map_err(|failure| failure.to_string())
}

pub fn reconcile_official_extensions_with_progress(
    home: &Path,
    cancel: &CancellationToken,
    on_progress: &mut dyn FnMut(usize, usize, &str),
) -> Result<OfficialSyncReport, CommandFailure> {
    let roots = lh_core::api::project_state::user_state_roots(home);
    let global_dir = roots.global_dir();
    let sentinel = roots.official_extensions_state_file();
    let extensions_dir = roots.global_extensions_dir();
    fs::create_dir_all(&extensions_dir).map_err(|error| error.to_string())?;
    let lock_path = roots.official_extensions_lock_file();
    if let Some(parent) = lock_path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let lock_file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|error| error.to_string())?;
    lock_official_state(&lock_file, cancel)?;

    let (mut state, was_legacy_format, file_exists) = read_official_state(&sentinel);
    let version = crate::update::current_version().to_owned();
    let mut dirty = was_legacy_format
        || !file_exists
        || state.synced_version.as_deref() != Some(version.as_str());
    state.synced_version = Some(version.clone());
    let mut report = OfficialSyncReport::default();

    let total = OFFICIAL_EXTENSIONS.len();
    let mut interrupted = false;
    for (index, extension) in OFFICIAL_EXTENSIONS.iter().enumerate() {
        interrupted = cancel.is_cancelled();
        if interrupted {
            break;
        }
        on_progress(index + 1, total, extension.name);
        reconcile_one_official(
            &extensions_dir,
            extension,
            &version,
            &mut state,
            &mut dirty,
            &mut report,
        )?;
    }

    if dirty {
        write_official_state(&global_dir, &sentinel, &state)?;
    }
    if interrupted {
        return Err(official_interrupted());
    }
    Ok(report)
}

pub(crate) fn directories_left_out_of_updates(home: &Path) -> BTreeSet<PathBuf> {
    let roots = lh_core::api::project_state::user_state_roots(home);
    let (state, _, _) = read_official_state(&roots.official_extensions_state_file());
    OFFICIAL_EXTENSIONS
        .iter()
        .filter(|extension| {
            state
                .extensions
                .get(extension.name)
                .is_some_and(|record| !record.version.is_empty() && record.content_hash.is_none())
        })
        .map(|extension| {
            (
                extension,
                roots.global_extensions_dir().join(extension.name),
            )
        })
        .filter(|(extension, directory)| {
            directory.exists()
                && installed_content_hash(directory) != Some(official_content_hash(extension))
        })
        .map(|(_, directory)| directory)
        .collect()
}

fn official_interrupted() -> CommandFailure {
    CommandFailure::Interrupted(t!(OFFICIAL_INTERRUPTED).to_string())
}

fn lock_official_state(
    lock_file: &fs::File,
    cancel: &CancellationToken,
) -> Result<(), CommandFailure> {
    loop {
        match lock_file.try_lock() {
            Ok(()) => return Ok(()),
            Err(fs::TryLockError::Error(error)) => return Err(error.to_string().into()),
            Err(fs::TryLockError::WouldBlock) if cancel.is_cancelled() => {
                return Err(official_interrupted());
            }
            Err(fs::TryLockError::WouldBlock) => std::thread::sleep(LOCK_RETRY_INTERVAL),
        }
    }
}

fn reconcile_one_official(
    extensions_dir: &Path,
    extension: &crate::ext::official_catalog::OfficialExtension,
    version: &str,
    state: &mut state::OfficialState,
    dirty: &mut bool,
    report: &mut OfficialSyncReport,
) -> Result<(), String> {
    let embedded_hash = official_content_hash(extension);
    let target = extensions_dir.join(extension.name);
    let target_exists = fs::symlink_metadata(&target).is_ok();
    let existing_record = state.extensions.get(extension.name).cloned();

    match existing_record {
        None => {
            if !target_exists {
                replace_extension_directory(&target, extension)?;
                set_record(state, extension.name, version, Some(embedded_hash), dirty);
                report.installed.push(extension.name);
                return Ok(());
            }
            let disk_hash = installed_content_hash(&target);
            if disk_hash.as_deref() == Some(embedded_hash.as_str()) {
                set_record(state, extension.name, version, Some(embedded_hash), dirty);
            } else if is_legacy_hash(extension.name, disk_hash.as_deref()) {
                replace_extension_directory(&target, extension)?;
                set_record(state, extension.name, version, Some(embedded_hash), dirty);
                report.updated.push(extension.name);
            } else {
                set_record(state, extension.name, version, None, dirty);
                report.skipped_modified.push(extension.name);
            }
        }
        Some(record) => {
            if !target_exists {
                return Ok(());
            }
            let disk_hash = installed_content_hash(&target);
            if disk_hash.as_deref() == Some(embedded_hash.as_str()) {
                set_record(state, extension.name, version, Some(embedded_hash), dirty);
            } else if record
                .content_hash
                .as_deref()
                .is_some_and(|hash| disk_hash.as_deref() == Some(hash))
                || (record.content_hash.is_none()
                    && is_legacy_hash(extension.name, disk_hash.as_deref()))
            {
                replace_extension_directory(&target, extension)?;
                set_record(state, extension.name, version, Some(embedded_hash), dirty);
                report.updated.push(extension.name);
            } else {
                set_record(state, extension.name, version, None, dirty);
                report.skipped_modified.push(extension.name);
            }
        }
    }
    Ok(())
}

pub fn format_official_sync_summary(
    report: &OfficialSyncReport,
    styled: bool,
    show_up_to_date: bool,
) -> Option<String> {
    if report.is_empty() {
        return show_up_to_date
            .then(|| cli_ui::format_ok(t!(OFFICIAL_UP_TO_DATE).as_ref(), styled));
    }
    let mut lines = Vec::new();
    if !report.installed.is_empty() {
        lines.push(cli_ui::format_ok(
            t!(
                OFFICIAL_INSTALLED_MANY,
                names = report.installed.join(", ").as_str()
            )
            .as_ref(),
            styled,
        ));
    }
    if !report.updated.is_empty() {
        lines.push(cli_ui::format_ok(
            t!(
                OFFICIAL_UPDATED_MANY,
                names = report.updated.join(", ").as_str()
            )
            .as_ref(),
            styled,
        ));
    }
    if !report.skipped_modified.is_empty() {
        lines.push(cli_ui::format_warn(
            t!(
                OFFICIAL_SKIPPED_MODIFIED,
                names = report.skipped_modified.join(", ").as_str()
            )
            .as_ref(),
            styled,
        ));
    }
    Some(lines.join("\n"))
}

pub fn parse_official_spec(source: &str) -> Option<Option<&str>> {
    let trimmed = source.trim();
    if trimmed == "official" {
        return Some(None);
    }
    trimmed
        .strip_prefix("official:")
        .or_else(|| trimmed.strip_prefix("official/"))
        .map(|name| {
            let clean = name.trim();
            if clean.is_empty() || clean == "all" {
                None
            } else {
                Some(clean)
            }
        })
}
