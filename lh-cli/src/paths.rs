use std::{ffi::OsString, path::PathBuf};

pub fn home() -> PathBuf {
    resolve_home_with(|key| std::env::var_os(key), cfg!(windows))
}

fn resolve_home_with(
    get_var: impl Fn(&str) -> Option<OsString>,
    is_windows: bool,
) -> PathBuf {
    if let Some(home) = non_empty(&get_var, "HOME") {
        return PathBuf::from(home);
    }
    if is_windows {
        if let Some(profile) = non_empty(&get_var, "USERPROFILE") {
            return PathBuf::from(profile);
        }
        if let (Some(drive), Some(path)) = (
            non_empty(&get_var, "HOMEDRIVE"),
            non_empty(&get_var, "HOMEPATH"),
        ) {
            let mut combined = PathBuf::from(drive);
            combined.push(path);
            return combined;
        }
    }
    PathBuf::from(".")
}

fn non_empty(get_var: &impl Fn(&str) -> Option<OsString>, key: &str) -> Option<OsString> {
    get_var(key).filter(|value| !value.is_empty())
}
