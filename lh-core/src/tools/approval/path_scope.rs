use std::path::{Component, Path, PathBuf, Prefix};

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
    let scope_components: Vec<Component<'_>> = scope.components().collect();
    let path_components: Vec<Component<'_>> = path.components().collect();
    if path_components.len() < scope_components.len() {
        return false;
    }
    scope_components
        .iter()
        .zip(&path_components)
        .all(|(left, right)| components_equal(*left, *right))
}

pub fn common_scope(paths: &[PathBuf]) -> Option<PathBuf> {
    let first = paths.first()?;
    let mut common: Vec<Component<'_>> = first.components().collect();
    for path in &paths[1..] {
        let components: Vec<Component<'_>> = path.components().collect();
        let length = common
            .iter()
            .zip(&components)
            .take_while(|(left, right)| components_equal(**left, **right))
            .count();
        common.truncate(length);
    }
    let mut scope = PathBuf::new();
    for component in common {
        scope.push(component.as_os_str());
    }
    Some(scope)
}

fn components_equal(left: Component<'_>, right: Component<'_>) -> bool {
    if !cfg!(windows) {
        return left == right;
    }
    match (left, right) {
        (Component::Normal(a), Component::Normal(b)) => {
            a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
        }
        (Component::Prefix(a), Component::Prefix(b)) => prefixes_equal(a.kind(), b.kind()),
        _ => left == right,
    }
}

fn prefixes_equal(left: Prefix<'_>, right: Prefix<'_>) -> bool {
    match (left, right) {
        (
            Prefix::Disk(a) | Prefix::VerbatimDisk(a),
            Prefix::Disk(b) | Prefix::VerbatimDisk(b),
        ) => a.eq_ignore_ascii_case(&b),
        (
            Prefix::UNC(server_a, share_a) | Prefix::VerbatimUNC(server_a, share_a),
            Prefix::UNC(server_b, share_b) | Prefix::VerbatimUNC(server_b, share_b),
        ) => {
            server_a
                .to_string_lossy()
                .eq_ignore_ascii_case(&server_b.to_string_lossy())
                && share_a
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&share_b.to_string_lossy())
        }
        _ => left == right,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn abs(suffix: &str) -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(format!("C:\\{}", suffix.replace('/', "\\")))
        } else {
            PathBuf::from(format!("/{suffix}"))
        }
    }

    #[test]
    fn lexical_normalization_removes_dot_and_parent_components() {
        assert_eq!(
            normalize_lexically(&abs("work/a/./b/../c")),
            abs("work/a/c")
        );
        assert_eq!(normalize_lexically(&abs("../work")), abs("work"));
        assert_eq!(
            normalize_lexically(Path::new("a/../../b")),
            PathBuf::from("../b")
        );
    }

    #[test]
    fn containment_compares_path_components() {
        assert!(is_within(&abs("work"), &abs("work/a")));
        assert!(is_within(&abs("work/a"), &abs("work/a")));
        assert!(!is_within(&abs("work/a"), &abs("work/ab")));
        assert!(!is_within(&abs("work"), &abs("other")));
    }

    #[test]
    fn a_common_scope_is_the_longest_shared_prefix() {
        assert_eq!(
            common_scope(&[abs("work/a/file.txt"), abs("work/a/other.txt")]),
            Some(abs("work/a"))
        );
        assert_eq!(
            common_scope(&[abs("work/a/file.txt")]),
            Some(abs("work/a/file.txt"))
        );
        assert_eq!(common_scope(&[]), None);
    }
}
