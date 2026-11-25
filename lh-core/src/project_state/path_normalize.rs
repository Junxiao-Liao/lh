use std::{
    fs, io,
    path::{Component, Path, PathBuf, Prefix},
};

pub fn strip_windows_verbatim_prefix(path: PathBuf) -> PathBuf {
    if !cfg!(windows) {
        return path;
    }
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return path;
    };
    match prefix.kind() {
        Prefix::VerbatimDisk(drive) => {
            let mut clean = PathBuf::from(format!("{}:\\", drive as char));
            for component in components {
                if !matches!(component, Component::RootDir) {
                    clean.push(component.as_os_str());
                }
            }
            clean
        }
        Prefix::VerbatimUNC(server, share) => {
            let mut clean = PathBuf::from(r"\\");
            clean.push(server);
            clean.push(share);
            for component in components {
                if !matches!(component, Component::RootDir) {
                    clean.push(component.as_os_str());
                }
            }
            clean
        }
        _ => path,
    }
}

pub fn canonicalize_clean(path: &Path) -> io::Result<PathBuf> {
    fs::canonicalize(path).map(strip_windows_verbatim_prefix)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn strip_verbatim_preserves_ordinary_paths() {
        let path = PathBuf::from("relative/path.txt");
        assert_eq!(strip_windows_verbatim_prefix(path.clone()), path);
    }
}
