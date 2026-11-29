use std::{collections::BTreeMap, fs, io::IsTerminal, path::Path};

use lh_core::InstallScope;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::cli_ui;

pub struct OfficialExtension {
    pub name: &'static str,
    pub manifest: &'static str,
    pub entry: Option<&'static str>,
}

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
    extensions: BTreeMap<String, OfficialExtensionRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct OfficialExtensionRecord {
    version: String,
    content_hash: Option<String>,
}

const LEGACY_SEEDED_EXTENSIONS: &[&str] = &[
    "openrouter",
    "openai",
    "anthropic",
    "gemini",
    "web_fetch",
    "web_search",
];

const LEGACY_OFFICIAL_HASHES: &[(&str, &str)] = &[
    (
        "agy",
        "e21300c3ffeda6de71630999a77cf55289c54dc762831b186ac89fbba340cbf0",
    ),
    (
        "anthropic",
        "31ee39c3ccabb3cbfd3a23acee2b4b749c349126f5893a51867bda3a5070e88c",
    ),
    (
        "claude",
        "ea6b29db7001cb742000edd964db9022994ce50d626fb17fc07c18f96ecf3b74",
    ),
    (
        "codex",
        "d8e9f977ab7e59c030dd56c7735033cbafb05a6b9169354e6b67a43e591f2285",
    ),
    (
        "gemini",
        "3f8726b473286fea6da01b5ba1ba67a14eafa602751aa5ae9fb9a731f41e3a7c",
    ),
    (
        "openai",
        "7e788bf4e76a72bbe4d32c9d39b06c726e4f1e05694b1280d13595b9facfa4cb",
    ),
    (
        "openrouter",
        "b3330fdf342ac0f7a1950240f5fd822648455f09359852e82577c4090358502f",
    ),
    (
        "web_fetch",
        "0069778e1799033fc8e6d9ec3a5bc314f2b91139b962555ede2681fce0b45902",
    ),
    (
        "web_search",
        "89d3eaab5cc23400650e208e38e52cac4975676d9ee746d46c03b42f5504c4ba",
    ),
];

pub const OFFICIAL_EXTENSIONS: &[OfficialExtension] = &[
    OfficialExtension {
        name: "openrouter",
        manifest: include_str!("../../../extensions/openrouter/extension.toml"),
        entry: None,
    },
    OfficialExtension {
        name: "openai",
        manifest: include_str!("../../../extensions/openai/extension.toml"),
        entry: None,
    },
    OfficialExtension {
        name: "anthropic",
        manifest: include_str!("../../../extensions/anthropic/extension.toml"),
        entry: None,
    },
    OfficialExtension {
        name: "gemini",
        manifest: include_str!("../../../extensions/gemini/extension.toml"),
        entry: Some(include_str!("../../../extensions/gemini/main.lua")),
    },
    OfficialExtension {
        name: "web_fetch",
        manifest: include_str!("../../../extensions/web_fetch/extension.toml"),
        entry: Some(include_str!("../../../extensions/web_fetch/main.lua")),
    },
    OfficialExtension {
        name: "web_search",
        manifest: include_str!("../../../extensions/web_search/extension.toml"),
        entry: Some(include_str!("../../../extensions/web_search/main.lua")),
    },
    OfficialExtension {
        name: "claude",
        manifest: include_str!("../../../extensions/claude/extension.toml"),
        entry: None,
    },
    OfficialExtension {
        name: "codex",
        manifest: include_str!("../../../extensions/codex/extension.toml"),
        entry: None,
    },
    OfficialExtension {
        name: "agy",
        manifest: include_str!("../../../extensions/agy/extension.toml"),
        entry: None,
    },
];

pub fn ensure_auto_installed(home: &Path) -> Result<OfficialSyncReport, String> {
    reconcile_official_extensions(home)
}

pub fn reconcile_official_extensions(home: &Path) -> Result<OfficialSyncReport, String> {
    let data_dir = lh_core::user_data_directory(home);
    let sentinel = data_dir.join(".official-extensions-seeded");
    let extensions_dir = data_dir.join("extensions");
    fs::create_dir_all(&extensions_dir).map_err(|error| error.to_string())?;

    let (mut state, was_legacy_format, file_exists) = read_official_state(&sentinel);
    let mut dirty = was_legacy_format || !file_exists;
    let version = crate::update::current_version().to_owned();
    let mut report = OfficialSyncReport::default();

    for extension in OFFICIAL_EXTENSIONS {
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
                    report.skipped_modified.push(extension.name);
                }
            }
        }
    }

    if dirty {
        write_official_state(&data_dir, &sentinel, &state)?;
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
            .then(|| cli_ui::format_ok("official extensions are up to date", styled));
    }
    let mut lines = Vec::new();
    if !report.installed.is_empty() {
        lines.push(cli_ui::format_ok(
            &format!(
                "installed official extensions: {}",
                report.installed.join(", ")
            ),
            styled,
        ));
    }
    if !report.updated.is_empty() {
        lines.push(cli_ui::format_ok(
            &format!("updated official extensions: {}", report.updated.join(", ")),
            styled,
        ));
    }
    if !report.skipped_modified.is_empty() {
        lines.push(cli_ui::format_warn(
            &format!(
                "skipped locally modified official extensions: {} (move custom edits to extensions-overrides/ or run 'lh install official:<name>')",
                report.skipped_modified.join(", ")
            ),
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
        InstallScope::User => lh_core::user_data_directory(home).join("extensions"),
        InstallScope::Project => workspace_root.join(".agents").join("extensions"),
    };
    fs::create_dir_all(&target_root).map_err(|error| error.to_string())?;
    let selected: Vec<&OfficialExtension> = match name {
        None => OFFICIAL_EXTENSIONS.iter().collect(),
        Some(wanted) => {
            let Some(found) = OFFICIAL_EXTENSIONS.iter().find(|ext| ext.name == wanted) else {
                let available: Vec<&str> = OFFICIAL_EXTENSIONS.iter().map(|ext| ext.name).collect();
                return Err(format!(
                    "unknown official extension '{wanted}' (available: {})",
                    available.join(", ")
                ));
            };
            vec![found]
        }
    };
    let styled = cli_ui::colors_enabled(std::io::stdout().is_terminal());
    let mut lines = Vec::new();
    for extension in &selected {
        let dir = target_root.join(extension.name);
        replace_extension_directory(&dir, extension)?;
        let line = format!(
            "installed official extension {} -> {}",
            extension.name,
            dir.display()
        );
        lines.push(cli_ui::format_ok(&line, styled));
    }
    if scope == InstallScope::User {
        let data_dir = lh_core::user_data_directory(home);
        let sentinel = data_dir.join(".official-extensions-seeded");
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
        write_official_state(&data_dir, &sentinel, &state)?;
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

fn is_legacy_hash(name: &str, disk_hash: Option<&str>) -> bool {
    let Some(hash) = disk_hash else {
        return false;
    };
    LEGACY_OFFICIAL_HASHES
        .iter()
        .any(|(ext_name, legacy_hash)| *ext_name == name && *legacy_hash == hash)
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
        return Err(format!(
            "extension path is not a regular directory: {}",
            dir.display()
        ));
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
            return Err(format!(
                "symlink not allowed in extension directory: {}",
                path.display()
            ));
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
            return Err(format!(
                "unsupported file type in extension directory: {}",
                path.display()
            ));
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
        ".official-extensions-seeded.{}.tmp",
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
    let parent = target.parent().ok_or_else(|| {
        format!(
            "cannot determine parent directory for {}",
            target.display()
        )
    })?;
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
