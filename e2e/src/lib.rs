#![allow(clippy::panic, clippy::indexing_slicing)]

pub mod acp_client;
pub mod failure_details;
pub mod fixtures;
pub mod mock_llm;
pub mod process;
pub mod pty;

use std::{fs, path::PathBuf, sync::OnceLock};

pub fn resolve_lh_bin() -> PathBuf {
    if let Some(path) = std::env::var_os("LH_BIN") {
        return PathBuf::from(path);
    }
    let binary_name = format!("lh{}", std::env::consts::EXE_SUFFIX);
    if let Ok(current_exe) = std::env::current_exe() {
        for directory in current_exe.ancestors().skip(1) {
            let binary = directory.join(&binary_name);
            if binary.is_file() {
                return binary;
            }
        }
    }
    let profile = std::env::var("LH_E2E_PROFILE").unwrap_or_else(|_| {
        if cfg!(debug_assertions) {
            "debug".to_owned()
        } else {
            "release".to_owned()
        }
    });
    if let Some(target_dir) = std::env::var_os("CARGO_TARGET_DIR") {
        return PathBuf::from(target_dir).join(&profile).join(&binary_name);
    }
    workspace_root()
        .join("target")
        .join(&profile)
        .join(binary_name)
}

pub fn lh_bin() -> &'static str {
    static BINARY: OnceLock<String> = OnceLock::new();
    BINARY
        .get_or_init(|| {
            let path = resolve_lh_bin();
            match path.into_os_string().into_string() {
                Ok(text) => text,
                Err(path) => panic!("lh binary path is not UTF-8: {path:?}"),
            }
        })
        .as_str()
}

pub fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map_or_else(
            || panic!("lh-e2e manifest directory has no workspace parent"),
            std::path::Path::to_path_buf,
        )
}

pub fn workspace_version() -> String {
    let manifest = workspace_root().join("Cargo.toml");
    let text = fs::read_to_string(&manifest).unwrap_or_else(|error| {
        panic!("failed to read {}: {error}", manifest.display());
    });
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(value) = trimmed.strip_prefix("version")
            && let Some((_, quoted)) = value.split_once('=')
        {
            return quoted.trim().trim_matches('"').to_owned();
        }
    }
    panic!("workspace version missing in {}", manifest.display());
}

pub fn lh_version() -> String {
    workspace_version()
}

pub fn current_variant() -> &'static str {
    if cfg!(feature = "bundled") {
        "bundled"
    } else {
        "slim"
    }
}

pub fn shell_create_file_command(path: &str) -> String {
    if cfg!(windows) {
        format!("New-Item -ItemType File -Path '{path}' -Force | Out-Null")
    } else {
        format!("touch {path}")
    }
}

pub fn shell_remove_file_command(path: &str) -> String {
    if cfg!(windows) {
        format!("Remove-Item -Path '{path}' -Force")
    } else {
        format!("rm -f {path}")
    }
}

pub fn unique_temp_path(prefix: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let serial = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("{prefix}-{}-{nanos}-{serial}", std::process::id()))
}
