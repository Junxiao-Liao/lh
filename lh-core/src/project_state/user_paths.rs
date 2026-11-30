use std::path::{Path, PathBuf};

const USER_DATA_DIRECTORY: &str = "lh";
const CONFIG_DATABASE: &str = "config.db";
const AUTH_DATABASE: &str = "auth.db";

pub fn user_data_directory(home: &Path) -> PathBuf {
    home.join(".local").join("share").join(USER_DATA_DIRECTORY)
}

pub fn user_config_database(home: &Path) -> PathBuf {
    user_data_directory(home).join(CONFIG_DATABASE)
}

pub fn user_auth_database(home: &Path) -> PathBuf {
    user_data_directory(home).join(AUTH_DATABASE)
}

pub fn user_extensions_directory(home: &Path) -> PathBuf {
    user_data_directory(home).join("extensions")
}

pub fn user_extensions_overrides_directory(home: &Path) -> PathBuf {
    user_data_directory(home).join("extensions-overrides")
}

pub fn user_agents_skills_directory(home: &Path) -> PathBuf {
    home.join(".agents").join("skills")
}

pub fn user_skills_directory(home: &Path) -> PathBuf {
    user_data_directory(home).join("skills")
}

pub fn sandbox_cache_directory(home: &Path) -> PathBuf {
    user_data_directory(home).join("cache").join("sandbox")
}
