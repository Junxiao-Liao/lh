use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub(crate) const LEGACY_AGENTS_DIR: &str = ".agents";

pub(crate) fn legacy_project_root(workspace_root: &Path) -> PathBuf {
    workspace_root.join(LEGACY_AGENTS_DIR)
}

pub(crate) fn legacy_project_config_database(workspace_root: &Path) -> PathBuf {
    legacy_project_root(workspace_root).join("config.db")
}

pub(crate) fn legacy_project_memory_directory(workspace_root: &Path) -> PathBuf {
    legacy_project_root(workspace_root).join("memory")
}

pub(crate) fn legacy_project_extensions_directory(workspace_root: &Path) -> PathBuf {
    legacy_project_root(workspace_root).join("extensions")
}

pub(crate) fn legacy_project_extensions_overrides_directory(workspace_root: &Path) -> PathBuf {
    legacy_project_root(workspace_root).join("extensions-overrides")
}

pub(crate) fn legacy_project_skills_directory(workspace_root: &Path) -> PathBuf {
    legacy_project_root(workspace_root).join("skills")
}

pub(crate) fn legacy_project_dynamic_workflows_directory(workspace_root: &Path) -> PathBuf {
    legacy_project_root(workspace_root).join("dynamic_workflows")
}

pub fn is_read_only_project_path(workspace_root: &Path, path: &Path) -> bool {
    path.starts_with(legacy_project_root(workspace_root))
}

pub fn read_only_project_themes_directory(workspace_root: &Path) -> PathBuf {
    legacy_project_root(workspace_root).join("themes")
}

pub(crate) fn legacy_user_skills_directory(home: &Path) -> PathBuf {
    home.join(LEGACY_AGENTS_DIR).join("skills")
}

pub(crate) fn legacy_deep_research_prefix() -> String {
    format!("{LEGACY_AGENTS_DIR}/deep_research/")
}

pub(crate) fn legacy_research_prefix() -> String {
    format!("{LEGACY_AGENTS_DIR}/research/")
}

pub(crate) fn legacy_sessions_prefix() -> String {
    format!("{LEGACY_AGENTS_DIR}/sessions/")
}

pub(crate) fn copy_file_if_missing(source: &Path, destination: &Path) -> io::Result<()> {
    if destination.exists() || !source.is_file() {
        return Ok(());
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(source, destination)?;
    Ok(())
}

pub(crate) fn copy_directory_if_empty(source: &Path, destination: &Path) -> io::Result<()> {
    if !source.is_dir() {
        return Ok(());
    }
    if destination.is_dir()
        && fs::read_dir(destination).is_ok_and(|mut entries| entries.next().is_some())
    {
        return Ok(());
    }
    copy_directory_recursive(source, destination)
}

fn copy_directory_recursive(source: &Path, destination: &Path) -> io::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let source_path = entry.path();
        let meta = fs::symlink_metadata(&source_path)?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let target_path = destination.join(entry.file_name());
        if meta.is_dir() {
            copy_directory_recursive(&source_path, &target_path)?;
        } else if meta.is_file() && !target_path.exists() {
            fs::copy(&source_path, &target_path)?;
        }
    }
    Ok(())
}
