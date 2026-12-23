use std::path::{Path, PathBuf};

use lh_core::api::config::WriteScope;
use lh_core::api::extensions::{ExtensionActivationSource, InstallScope};
use lh_core::bootstrap;
use rust_i18n::t;

use crate::ext::strings::NOT_INSTALLED;

pub(super) fn activation_source_for(name: &str, scope: InstallScope) -> ExtensionActivationSource {
    if scope == InstallScope::Project {
        ExtensionActivationSource::Project
    } else if crate::ext::is_official_extension(name) {
        ExtensionActivationSource::Official
    } else {
        ExtensionActivationSource::User
    }
}

pub(super) fn list_source_tag(name: &str, scope: InstallScope) -> &'static str {
    if scope == InstallScope::Project {
        "project-ro"
    } else if crate::ext::is_official_extension(name) {
        "official"
    } else {
        "user"
    }
}

pub(super) fn write_to_install_scope(scope: WriteScope) -> InstallScope {
    match scope {
        WriteScope::Project => InstallScope::Project,
        WriteScope::Global => InstallScope::User,
    }
}

pub(super) fn resolve_verify_target(
    workspace_root: &Path,
    home: &Path,
    target: &str,
    scope: InstallScope,
) -> Result<(PathBuf, InstallScope), String> {
    let path = Path::new(target);
    if path.is_dir() {
        return Ok((path.to_path_buf(), scope));
    }
    bootstrap::locate_extension(workspace_root, home, target, Some(scope))
        .map(|(directory, resolved_scope, _)| (directory, resolved_scope))
        .ok_or_else(|| t!(NOT_INSTALLED, name = target, scope = scope.as_str()).to_string())
}

pub(super) fn list_extension_files(directory: &Path) -> Vec<String> {
    let mut files = Vec::new();
    collect_extension_files(directory, directory, &mut files);
    files.sort();
    files
}

fn collect_extension_files(root: &Path, directory: &Path, files: &mut Vec<String>) {
    if files.len() >= 200 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect_extension_files(root, &path, files);
        } else if kind.is_file()
            && let Ok(relative) = path.strip_prefix(root)
        {
            files.push(relative.to_string_lossy().into_owned());
        }
    }
}

pub(super) fn read_manifest(directory: &Path) -> Option<String> {
    std::fs::read_to_string(directory.join("extension.toml")).ok()
}

pub(super) fn workspace_for_scope(cwd: &Path, scope: InstallScope) -> Result<PathBuf, String> {
    match scope {
        InstallScope::Project => {
            let root = lh_core::api::project_state::resolve_workspace_root(cwd)
                .map_err(|error| error.to_string())?;
            lh_core::api::project_state::ensure_state_tree(&root)
                .map_err(|error| error.to_string())?;
            Ok(root)
        }
        InstallScope::User => Ok(lh_core::api::project_state::resolve_workspace_root(cwd)
            .unwrap_or_else(|_| cwd.to_path_buf())),
    }
}
