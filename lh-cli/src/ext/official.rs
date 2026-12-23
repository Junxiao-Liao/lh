use std::{collections::BTreeMap, fs, io::IsTerminal, path::Path};

use fs4::fs_std::FileExt;
use lh_core::api::extensions::InstallScope;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use rust_i18n::t;

use crate::cli_ui;

use super::strings::{
    ERROR_NO_PARENT, ERROR_NOT_DIRECTORY, ERROR_SYMLINK, ERROR_UNSUPPORTED_FILE_TYPE,
    OFFICIAL_INSTALLED_MANY, OFFICIAL_INSTALLED_ONE, OFFICIAL_SKIPPED_MODIFIED, OFFICIAL_UNKNOWN,
    OFFICIAL_UP_TO_DATE, OFFICIAL_UPDATED_MANY, PROGRESS_INSTALLED_OFFICIAL,
    PROGRESS_INSTALLED_OFFICIAL_ONE, PROGRESS_INSTALLING_OFFICIAL,
    PROGRESS_INSTALLING_OFFICIAL_ONE, PROGRESS_OFFICIAL_ITEM,
};

use super::official_catalog::{
    LEGACY_SEEDED_EXTENSIONS, OFFICIAL_EXTENSIONS, OfficialExtension, is_legacy_hash,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OfficialSyncReport {
    pub installed: Vec<&'static str>,
    pub updated: Vec<&'static str>,
    pub skipped_modified: Vec<&'static str>,
}

impl OfficialSyncReport {
    pub fn has_changes(&self) -> bool {
        !self.installed.is_empty() || !self.updated.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        self.installed.is_empty() && self.updated.is_empty() && self.skipped_modified.is_empty()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
struct OfficialState {
    #[serde(default)]
    synced_version: Option<String>,
    extensions: BTreeMap<String, OfficialExtensionRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct OfficialExtensionRecord {
    version: String,
    content_hash: Option<String>,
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
    reconcile_official_extensions_with_progress(home, &mut |_, _, _| {})
}

pub fn reconcile_official_extensions_with_progress(
    home: &Path,
    on_progress: &mut dyn FnMut(usize, usize, &str),
) -> Result<OfficialSyncReport, String> {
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
    lock_file
        .lock_exclusive()
        .map_err(|error| error.to_string())?;

    let (mut state, was_legacy_format, file_exists) = read_official_state(&sentinel);
    let version = crate::update::current_version().to_owned();
    let mut dirty = was_legacy_format
        || !file_exists
        || state.synced_version.as_deref() != Some(version.as_str());
    state.synced_version = Some(version.clone());
    let mut report = OfficialSyncReport::default();

    let total = OFFICIAL_EXTENSIONS.len();
    for (index, extension) in OFFICIAL_EXTENSIONS.iter().enumerate() {
        on_progress(index + 1, total, extension.name);
        let embedded_hash = official_content_hash(extension);
        let target = extensions_dir.join(extension.name);
        let target_exists = fs::symlink_metadata(&target).is_ok();
        let existing_record = state.extensions.get(extension.name).cloned();

        match existing_record {
            None => {
                if !target_exists {
                    replace_extension_directory(&target, extension)?;
                    set_record(
                        &mut state,
                        extension.name,
                        &version,
                        Some(embedded_hash),
                        &mut dirty,
                    );
                    report.installed.push(extension.name);
                } else {
                    let disk_hash = directory_content_hash(&target).ok();
                    if disk_hash.as_deref() == Some(embedded_hash.as_str()) {
                        set_record(
                            &mut state,
                            extension.name,
                            &version,
                            Some(embedded_hash),
                            &mut dirty,
                        );
                    } else if is_legacy_hash(extension.name, disk_hash.as_deref()) {
                        replace_extension_directory(&target, extension)?;
                        set_record(
                            &mut state,
                            extension.name,
                            &version,
                            Some(embedded_hash),
                            &mut dirty,
                        );
                        report.updated.push(extension.name);
                    } else {
                        set_record(&mut state, extension.name, &version, None, &mut dirty);
                        report.skipped_modified.push(extension.name);
                    }
                }
            }
            Some(record) => {
                if !target_exists {
                    continue;
                }
                let disk_hash = directory_content_hash(&target).ok();
                if disk_hash.as_deref() == Some(embedded_hash.as_str()) {
                    set_record(
                        &mut state,
                        extension.name,
                        &version,
                        Some(embedded_hash),
                        &mut dirty,
                    );
                } else if record
                    .content_hash
                    .as_deref()
                    .is_some_and(|hash| disk_hash.as_deref() == Some(hash))
                    || (record.content_hash.is_none()
                        && is_legacy_hash(extension.name, disk_hash.as_deref()))
                {
                    replace_extension_directory(&target, extension)?;
                    set_record(
                        &mut state,
                        extension.name,
                        &version,
                        Some(embedded_hash),
                        &mut dirty,
                    );
                    report.updated.push(extension.name);
                } else {
                    set_record(&mut state, extension.name, &version, None, &mut dirty);
                    report.skipped_modified.push(extension.name);
                }
            }
        }
    }

    if dirty {
        write_official_state(&global_dir, &sentinel, &state)?;
    }
    Ok(report)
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

pub fn install_official(
    workspace_root: &Path,
    home: &Path,
    scope: InstallScope,
    name: Option<&str>,
) -> Result<String, String> {
    let target_root = match scope {
        InstallScope::User => lh_core::api::project_state::user_extensions_directory(home),
        InstallScope::Project => lh_core::api::project_state::project_extensions_directory(workspace_root),
    };
    fs::create_dir_all(&target_root).map_err(|error| error.to_string())?;
    let selected: Vec<&OfficialExtension> = match name {
        None => OFFICIAL_EXTENSIONS.iter().collect(),
        Some(wanted) => {
            let Some(found) = OFFICIAL_EXTENSIONS.iter().find(|ext| ext.name == wanted) else {
                let available: Vec<&str> = OFFICIAL_EXTENSIONS.iter().map(|ext| ext.name).collect();
                return Err(t!(
                    OFFICIAL_UNKNOWN,
                    name = wanted,
                    available = available.join(", ").as_str()
                )
                .to_string());
            };
            vec![found]
        }
    };
    let styled = cli_ui::colors_enabled(std::io::stdout().is_terminal());
    let status = cli_ui::CliStatusBar::stderr();
    let total = selected.len();
    if total == 1 {
        let label = t!(PROGRESS_INSTALLING_OFFICIAL_ONE, name = selected[0].name).to_string();
        status.start_spinner(1, 1, &label);
    } else {
        status.start_items(1, 1, t!(PROGRESS_INSTALLING_OFFICIAL).as_ref(), total as u64);
    }
    let mut lines = Vec::new();
    for (index, extension) in selected.iter().enumerate() {
        if total > 1 {
            let detail = t!(
                PROGRESS_OFFICIAL_ITEM,
                current = (index + 1).to_string(),
                total = total.to_string(),
                name = extension.name
            )
            .to_string();
            status.set_item_progress((index + 1) as u64, total as u64, &detail);
        }
        let dir = target_root.join(extension.name);
        if let Err(error) = replace_extension_directory(&dir, extension) {
            let fail_label = if total == 1 {
                t!(PROGRESS_INSTALLING_OFFICIAL_ONE, name = extension.name).to_string()
            } else {
                t!(PROGRESS_INSTALLING_OFFICIAL).to_string()
            };
            status.finish_err(1, 1, &fail_label);
            return Err(error);
        }
        let line = t!(
            OFFICIAL_INSTALLED_ONE,
            name = extension.name,
            path = dir.display().to_string()
        )
        .to_string();
        lines.push(cli_ui::format_ok(&line, styled));
    }
    if scope == InstallScope::User {
        let roots = lh_core::api::project_state::user_state_roots(home);
        let global_dir = roots.global_dir();
        let sentinel = roots.official_extensions_state_file();
        let (mut state, _, _) = read_official_state(&sentinel);
        let version = crate::update::current_version().to_owned();
        let mut dirty = true;
        for extension in &selected {
            set_record(
                &mut state,
                extension.name,
                &version,
                Some(official_content_hash(extension)),
                &mut dirty,
            );
        }
        if name.is_none() {
            state.synced_version = Some(version);
        }
        if let Err(error) = write_official_state(&global_dir, &sentinel, &state) {
            let fail_label = if total == 1 {
                t!(PROGRESS_INSTALLING_OFFICIAL_ONE, name = selected[0].name).to_string()
            } else {
                t!(PROGRESS_INSTALLING_OFFICIAL).to_string()
            };
            status.finish_err(1, 1, &fail_label);
            return Err(error);
        }
    }
    if total == 1 {
        let done_label = t!(PROGRESS_INSTALLED_OFFICIAL_ONE, name = selected[0].name).to_string();
        status.finish_ok(1, 1, &done_label);
    } else {
        let done_label = t!(PROGRESS_INSTALLED_OFFICIAL, count = total.to_string()).to_string();
        status.finish_ok(1, 1, &done_label);
    }
    Ok(lines.join("\n"))
}

fn set_record(
    state: &mut OfficialState,
    name: &str,
    version: &str,
    content_hash: Option<String>,
    dirty: &mut bool,
) {
    let desired = OfficialExtensionRecord {
        version: version.to_owned(),
        content_hash,
    };
    if state.extensions.get(name) != Some(&desired) {
        state.extensions.insert(name.to_owned(), desired);
        *dirty = true;
    }
}

fn official_content_hash(extension: &OfficialExtension) -> String {
    let mut files = vec![("extension.toml", extension.manifest.as_bytes())];
    if let Some(entry) = extension.entry {
        files.push(("main.lua", entry.as_bytes()));
    }
    hash_files(&mut files)
}

fn directory_content_hash(dir: &Path) -> Result<String, String> {
    let root_meta = fs::symlink_metadata(dir).map_err(|error| error.to_string())?;
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return Err(t!(ERROR_NOT_DIRECTORY, path = dir.display().to_string()).to_string());
    }
    let mut files = Vec::new();
    collect_directory_files(dir, dir, &mut files)?;
    let mut refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(rel, bytes)| (rel.as_str(), bytes.as_slice()))
        .collect();
    Ok(hash_files(&mut refs))
}

fn collect_directory_files(
    root: &Path,
    current: &Path,
    files: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), String> {
    let entries = fs::read_dir(current).map_err(|error| error.to_string())?;
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
        if meta.file_type().is_symlink() {
            return Err(t!(ERROR_SYMLINK, path = path.display().to_string()).to_string());
        }
        if meta.is_dir() {
            collect_directory_files(root, &path, files)?;
        } else if meta.is_file() {
            let rel = path.strip_prefix(root).map_err(|error| error.to_string())?;
            let rel_posix = rel
                .components()
                .map(|component| component.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            let bytes = fs::read(&path).map_err(|error| error.to_string())?;
            files.push((rel_posix, bytes));
        } else {
            return Err(t!(
                ERROR_UNSUPPORTED_FILE_TYPE,
                path = path.display().to_string()
            )
            .to_string());
        }
    }
    Ok(())
}

fn hash_files(files: &mut [(&str, &[u8])]) -> String {
    files.sort_by(|a, b| a.0.cmp(b.0));
    let mut hasher = Sha256::new();
    for (rel, bytes) in files {
        hasher.update(rel.as_bytes());
        hasher.update(b"\0");
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(*bytes);
    }
    hex_encode(&hasher.finalize())
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn read_official_state(sentinel: &Path) -> (OfficialState, bool, bool) {
    let Ok(content) = fs::read_to_string(sentinel) else {
        return (OfficialState::default(), false, false);
    };
    let trimmed = content.trim();
    if trimmed.starts_with('{') {
        if let Ok(state) = serde_json::from_str::<OfficialState>(trimmed) {
            return (state, false, true);
        }
        return (OfficialState::default(), true, true);
    }
    let mut state = OfficialState::default();
    for line in content.lines() {
        let line_trimmed = line.trim();
        if line_trimmed.is_empty() {
            continue;
        }
        if line_trimmed == "1" {
            for name in LEGACY_SEEDED_EXTENSIONS {
                state.extensions.insert(
                    (*name).to_owned(),
                    OfficialExtensionRecord {
                        version: String::new(),
                        content_hash: None,
                    },
                );
            }
        } else {
            state.extensions.insert(
                line_trimmed.to_owned(),
                OfficialExtensionRecord {
                    version: String::new(),
                    content_hash: None,
                },
            );
        }
    }
    (state, true, true)
}

fn write_official_state(
    data_dir: &Path,
    sentinel: &Path,
    state: &OfficialState,
) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|error| error.to_string())?;
    let mut json = serde_json::to_string_pretty(state).map_err(|error| error.to_string())?;
    json.push('\n');
    let temp = data_dir.join(format!(
        ".official-extensions.{}.tmp",
        std::process::id()
    ));
    fs::write(&temp, json).map_err(|error| error.to_string())?;
    if let Err(first_error) = fs::rename(&temp, sentinel) {
        if sentinel.exists()
            && fs::remove_file(sentinel).is_ok()
            && fs::rename(&temp, sentinel).is_ok()
        {
            return Ok(());
        }
        let _ = fs::remove_file(&temp);
        return Err(first_error.to_string());
    }
    Ok(())
}

fn remove_path_any(path: &Path) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.is_dir() {
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}

fn replace_extension_directory(target: &Path, extension: &OfficialExtension) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| t!(ERROR_NO_PARENT, path = target.display().to_string()).to_string())?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let pid = std::process::id();
    let staging = parent.join(format!(".staging-official-{}-{pid}", extension.name));
    let backup = parent.join(format!(".backup-official-{}-{pid}", extension.name));
    remove_path_any(&staging);
    remove_path_any(&backup);

    let write_result = (|| -> Result<(), String> {
        fs::create_dir_all(&staging).map_err(|error| error.to_string())?;
        fs::write(staging.join("extension.toml"), extension.manifest)
            .map_err(|error| error.to_string())?;
        if let Some(entry) = extension.entry {
            fs::write(staging.join("main.lua"), entry).map_err(|error| error.to_string())?;
        }
        Ok(())
    })();
    if let Err(error) = write_result {
        remove_path_any(&staging);
        return Err(error);
    }

    let had_target = fs::symlink_metadata(target).is_ok();
    if had_target && let Err(error) = fs::rename(target, &backup) {
        remove_path_any(&staging);
        return Err(error.to_string());
    }
    if let Err(error) = fs::rename(&staging, target) {
        remove_path_any(&staging);
        if had_target {
            let _ = fs::rename(&backup, target);
        }
        return Err(error.to_string());
    }
    if had_target {
        remove_path_any(&backup);
    }
    Ok(())
}
