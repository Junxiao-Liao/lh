use std::path::{Path, PathBuf};

use super::legacy_read_only::legacy_user_skills_directory;
use super::roots::user_state_roots;

pub fn user_data_directory(home: &Path) -> PathBuf {
    user_state_roots(home).data_dir().to_path_buf()
}

pub(crate) fn user_config_database(home: &Path) -> PathBuf {
    user_state_roots(home).global_config_db()
}

pub(crate) fn user_auth_database(home: &Path) -> PathBuf {
    user_state_roots(home).auth_db()
}

pub fn user_extensions_directory(home: &Path) -> PathBuf {
    user_state_roots(home).global_extensions_dir()
}

pub(crate) fn user_extensions_overrides_directory(home: &Path) -> PathBuf {
    user_state_roots(home).global_extensions_overrides_dir()
}

pub(crate) fn user_agents_skills_directory(home: &Path) -> PathBuf {
    legacy_user_skills_directory(home)
}

pub(crate) fn user_skills_directory(home: &Path) -> PathBuf {
    user_state_roots(home).global_skills_dir()
}

pub(crate) fn global_dynamic_workflows_directory(home: &Path) -> PathBuf {
    user_state_roots(home).global_dynamic_workflows_dir()
}

pub fn global_themes_directory(home: &Path) -> PathBuf {
    user_state_roots(home).global_themes_dir()
}

pub fn sandbox_cache_directory(home: &Path) -> PathBuf {
    user_state_roots(home).sandbox_cache_dir()
}

pub fn user_staging_directory(home: &Path) -> PathBuf {
    user_state_roots(home).staging_dir()
}

pub fn user_exports_directory(home: &Path) -> PathBuf {
    user_state_roots(home).exports_dir()
}

pub fn user_crash_log_path(home: &Path) -> PathBuf {
    user_state_roots(home).crash_log()
}
