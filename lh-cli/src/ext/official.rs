use std::{collections::BTreeSet, fs, io::IsTerminal, path::Path};

use lh_core::InstallScope;

use crate::cli_ui;

pub struct OfficialExtension {
    pub name: &'static str,
    pub manifest: &'static str,
    pub entry: &'static str,
}

const LEGACY_SEEDED_EXTENSIONS: &[&str] = &[
    "openrouter",
    "openai",
    "anthropic",
    "gemini",
    "web_fetch",
    "web_search",
];

pub const OFFICIAL_EXTENSIONS: &[OfficialExtension] = &[
    OfficialExtension {
        name: "openrouter",
        manifest: include_str!("../../../extensions/openrouter/extension.toml"),
        entry: include_str!("../../../extensions/openrouter/main.lua"),
    },
    OfficialExtension {
        name: "openai",
        manifest: include_str!("../../../extensions/openai/extension.toml"),
        entry: include_str!("../../../extensions/openai/main.lua"),
    },
    OfficialExtension {
        name: "anthropic",
        manifest: include_str!("../../../extensions/anthropic/extension.toml"),
        entry: include_str!("../../../extensions/anthropic/main.lua"),
    },
    OfficialExtension {
        name: "gemini",
        manifest: include_str!("../../../extensions/gemini/extension.toml"),
        entry: include_str!("../../../extensions/gemini/main.lua"),
    },
    OfficialExtension {
        name: "web_fetch",
        manifest: include_str!("../../../extensions/web_fetch/extension.toml"),
        entry: include_str!("../../../extensions/web_fetch/main.lua"),
    },
    OfficialExtension {
        name: "web_search",
        manifest: include_str!("../../../extensions/web_search/extension.toml"),
        entry: include_str!("../../../extensions/web_search/main.lua"),
    },
    OfficialExtension {
        name: "claude",
        manifest: include_str!("../../../extensions/claude/extension.toml"),
        entry: include_str!("../../../extensions/claude/main.lua"),
    },
    OfficialExtension {
        name: "codex",
        manifest: include_str!("../../../extensions/codex/extension.toml"),
        entry: include_str!("../../../extensions/codex/main.lua"),
    },
    OfficialExtension {
        name: "agy",
        manifest: include_str!("../../../extensions/agy/extension.toml"),
        entry: include_str!("../../../extensions/agy/main.lua"),
    },
];

pub fn ensure_auto_installed(home: &Path) -> Result<Vec<&'static str>, String> {
    let data_dir = lh_core::user_data_directory(home);
    let sentinel = data_dir.join(".official-extensions-seeded");
    let mut seeded = read_seeded_sentinel(&sentinel);
    if OFFICIAL_EXTENSIONS
        .iter()
        .all(|extension| seeded.contains(extension.name))
    {
        return Ok(Vec::new());
    }
    let extensions_dir = data_dir.join("extensions");
    fs::create_dir_all(&extensions_dir).map_err(|error| error.to_string())?;
    let mut installed = Vec::new();
    for extension in OFFICIAL_EXTENSIONS {
        if seeded.contains(extension.name) {
            continue;
        }
        let target = extensions_dir.join(extension.name);
        if !target.join("extension.toml").is_file() {
            write_extension_files(&target, extension)?;
            installed.push(extension.name);
        }
        seeded.insert(extension.name.to_owned());
    }
    let _ = write_seeded_sentinel(&data_dir, &sentinel, &seeded);
    Ok(installed)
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
        write_extension_files(&dir, extension)?;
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
        let mut seeded = read_seeded_sentinel(&sentinel);
        for extension in &selected {
            seeded.insert(extension.name.to_owned());
        }
        let _ = write_seeded_sentinel(&data_dir, &sentinel, &seeded);
    }
    Ok(lines.join("\n"))
}

fn read_seeded_sentinel(sentinel: &Path) -> BTreeSet<String> {
    let mut seeded = BTreeSet::new();
    let Ok(content) = fs::read_to_string(sentinel) else {
        return seeded;
    };
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == "1" {
            for name in LEGACY_SEEDED_EXTENSIONS {
                seeded.insert((*name).to_owned());
            }
        } else {
            seeded.insert(trimmed.to_owned());
        }
    }
    seeded
}

fn write_seeded_sentinel(
    data_dir: &Path,
    sentinel: &Path,
    seeded: &BTreeSet<String>,
) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|error| error.to_string())?;
    let mut content = seeded.iter().cloned().collect::<Vec<_>>().join("\n");
    if !content.is_empty() {
        content.push('\n');
    }
    fs::write(sentinel, content).map_err(|error| error.to_string())
}

fn write_extension_files(dir: &Path, extension: &OfficialExtension) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    fs::write(dir.join("extension.toml"), extension.manifest).map_err(|error| error.to_string())?;
    fs::write(dir.join("main.lua"), extension.entry).map_err(|error| error.to_string())?;
    Ok(())
}
