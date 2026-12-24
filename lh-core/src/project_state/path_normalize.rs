use std::{
    ffi::OsString,
    io,
    path::{Component, Path, PathBuf},
};

pub(crate) fn strip_windows_verbatim_prefix(path: &Path) -> PathBuf {
    dunce::simplified(path).to_path_buf()
}

pub(crate) fn canonicalize_clean(path: &Path) -> io::Result<PathBuf> {
    dunce::canonicalize(path)
}

pub(crate) fn normalize_lexically(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => match normalized.components().next_back() {
                Some(Component::RootDir) | Some(Component::Prefix(_)) => {}
                Some(Component::Normal(_)) => {
                    normalized.pop();
                }
                _ => normalized.push(component.as_os_str()),
            },
            Component::Normal(part) => normalized.push(part),
        }
    }
    normalized
}

pub(crate) fn canonicalize_deepest_existing_ancestor(path: &Path) -> PathBuf {
    let clean = strip_windows_verbatim_prefix(&normalize_lexically(path));
    if let Ok(canonical) = canonicalize_clean(&clean) {
        return strip_windows_verbatim_prefix(&canonical);
    }
    let mut tail: Vec<OsString> = Vec::new();
    let mut current = clean.clone();
    loop {
        if let Ok(canonical) = canonicalize_clean(&current) {
            let mut resolved = strip_windows_verbatim_prefix(&canonical);
            for segment in tail.iter().rev() {
                resolved.push(segment);
            }
            return strip_windows_verbatim_prefix(&resolved);
        }
        let Some(name) = current.file_name().map(|name| name.to_os_string()) else {
            return clean;
        };
        tail.push(name);
        if !current.pop() {
            return clean;
        }
    }
}
