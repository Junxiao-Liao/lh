use std::path::{Component, Path, PathBuf};

pub fn normalize_lexically(path: &Path) -> PathBuf {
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

pub fn is_within(scope: &Path, path: &Path) -> bool {
    path == scope || path.starts_with(scope)
}

pub fn common_scope(paths: &[PathBuf]) -> Option<PathBuf> {
    let first = paths.first()?;
    let mut common: Vec<Component<'_>> = first.components().collect();
    for path in &paths[1..] {
        let components: Vec<Component<'_>> = path.components().collect();
        let length = common
            .iter()
            .zip(&components)
            .take_while(|(left, right)| left == right)
            .count();
        common.truncate(length);
    }
    let mut scope = PathBuf::new();
    for component in common {
        scope.push(component.as_os_str());
    }
    Some(scope)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn lexical_normalization_removes_dot_and_parent_components() {
        assert_eq!(
            normalize_lexically(Path::new("/work/a/./b/../c")),
            Path::new("/work/a/c")
        );
        assert_eq!(
            normalize_lexically(Path::new("/../work")),
            Path::new("/work")
        );
        assert_eq!(
            normalize_lexically(Path::new("a/../../b")),
            Path::new("../b")
        );
    }

    #[test]
    fn containment_compares_path_components() {
        assert!(is_within(Path::new("/work"), Path::new("/work/a")));
        assert!(is_within(Path::new("/work/a"), Path::new("/work/a")));
        assert!(!is_within(Path::new("/work/a"), Path::new("/work/ab")));
        assert!(!is_within(Path::new("/work"), Path::new("/other")));
    }

    #[test]
    fn a_common_scope_is_the_longest_shared_prefix() {
        assert_eq!(
            common_scope(&[
                PathBuf::from("/work/a/file.txt"),
                PathBuf::from("/work/a/other.txt")
            ]),
            Some(PathBuf::from("/work/a"))
        );
        assert_eq!(
            common_scope(&[PathBuf::from("/work/a/file.txt")]),
            Some(PathBuf::from("/work/a/file.txt"))
        );
        assert_eq!(common_scope(&[]), None);
    }
}
