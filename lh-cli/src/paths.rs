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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use std::collections::HashMap;

    use super::*;

    #[test]
    fn windows_resolves_userprofile_when_home_is_absent() {
        let vars = HashMap::from([("USERPROFILE", "C:\\Users\\alice")]);
        let resolved = resolve_home_with(|key| vars.get(key).map(OsString::from), true);
        assert_eq!(resolved, PathBuf::from("C:\\Users\\alice"));
    }

    #[test]
    fn windows_falls_back_to_homedrive_and_homepath() {
        let vars = HashMap::from([("HOMEDRIVE", "C:"), ("HOMEPATH", "\\Users\\bob")]);
        let resolved = resolve_home_with(|key| vars.get(key).map(OsString::from), true);
        let mut expected = PathBuf::from("C:");
        expected.push("\\Users\\bob");
        assert_eq!(resolved, expected);
    }

    #[test]
    fn explicit_home_overrides_userprofile_for_test_isolation() {
        let vars = HashMap::from([
            ("HOME", "/tmp/isolated-home"),
            ("USERPROFILE", "C:\\Users\\alice"),
        ]);
        let resolved = resolve_home_with(|key| vars.get(key).map(OsString::from), true);
        assert_eq!(resolved, PathBuf::from("/tmp/isolated-home"));
    }
}
