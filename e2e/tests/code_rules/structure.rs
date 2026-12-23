use std::fs;
use std::path::Path;

use super::{
    collect_rust_files, is_ident_continue, relative_path, strip_strings, workspace_root,
};

const MAX_PROD_LOC: usize = 500;
const MAX_E2E_LOC: usize = 600;
const MAX_DIR_RUST_FILES: usize = 18;
const FORBIDDEN_MODULE_NAMES: &[&str] = &[
    "util", "utils", "helper", "helpers", "common", "misc", "shared",
];
const FORBIDDEN_ALLOW_LINTS: &[&str] = &[
    "clippy::too_many_arguments",
    "clippy::too_many_lines",
    "clippy::cognitive_complexity",
    "clippy::unwrap_used",
    "clippy::expect_used",
];

fn check_loc_cap(root: &Path, dir: &Path, max_loc: usize, violations: &mut Vec<String>) {
    let mut files = Vec::new();
    collect_rust_files(dir, &mut files);
    files.sort();
    for path in files {
        let text = fs::read_to_string(&path).expect("readable Rust source file");
        let loc = text.lines().count();
        if loc > max_loc {
            violations.push(format!(
                "{}: {loc} LOC exceeds {max_loc}",
                relative_path(root, &path)
            ));
        }
    }
}

fn check_dir_file_cap(root: &Path, dir: &Path, violations: &mut Vec<String>) {
    let mut rust_count = 0usize;
    let mut subdirs = Vec::new();
    let entries = fs::read_dir(dir).expect("readable directory");
    for entry in entries {
        let path = entry.expect("readable entry").path();
        if path.is_dir() {
            subdirs.push(path);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            rust_count += 1;
        }
    }
    if rust_count > MAX_DIR_RUST_FILES {
        violations.push(format!(
            "{}: {rust_count} .rs files exceeds {MAX_DIR_RUST_FILES}",
            relative_path(root, dir)
        ));
    }
    subdirs.sort();
    for subdir in subdirs {
        check_dir_file_cap(root, &subdir, violations);
    }
}

fn check_generic_bucket_names(root: &Path, dir: &Path, violations: &mut Vec<String>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .expect("readable directory")
        .map(|entry| entry.expect("readable entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            if let Some(name) = path.file_name().and_then(|value| value.to_str())
                && FORBIDDEN_MODULE_NAMES.contains(&name)
            {
                violations.push(format!(
                    "{}: generic bucket directory name is forbidden",
                    relative_path(root, &path)
                ));
            }
            check_generic_bucket_names(root, &path, violations);
        } else if path.extension().is_some_and(|ext| ext == "rs")
            && let Some(stem) = path.file_stem().and_then(|value| value.to_str())
            && FORBIDDEN_MODULE_NAMES.contains(&stem)
        {
            violations.push(format!(
                "{}: generic bucket module name is forbidden",
                relative_path(root, &path)
            ));
        }
    }
}

fn skip_whitespace(bytes: &[u8], mut index: usize) -> usize {
    while bytes
        .get(index)
        .copied()
        .is_some_and(|b| b.is_ascii_whitespace())
    {
        index += 1;
    }
    index
}

fn find_allow_violations(text: &str) -> Vec<(usize, String)> {
    let stripped = strip_strings(text);
    let bytes = stripped.as_bytes();
    let mut violations = Vec::new();
    let mut index = 0usize;
    let mut line = 1usize;

    while let Some(&byte) = bytes.get(index) {
        if byte == b'\n' {
            line += 1;
            index += 1;
            continue;
        }
        if byte == b'#'
            && let Some((is_inner, args_compact, end)) = parse_allow_attr(bytes, index)
        {
            if is_inner {
                violations.push((
                    line,
                    "blanket #![allow(...)] forbidden in production src/".to_owned(),
                ));
            } else {
                for item in args_compact.split(',') {
                    if FORBIDDEN_ALLOW_LINTS.contains(&item) {
                        violations.push((
                            line,
                            format!("#[allow({item})] forbidden; use #[expect] or refactor"),
                        ));
                    }
                }
            }
            if let Some(slice) = bytes.get(index..end) {
                line += slice.iter().filter(|&&b| b == b'\n').count();
            }
            index = end;
            continue;
        }
        index += 1;
    }

    violations
}

fn parse_allow_attr(bytes: &[u8], hash_index: usize) -> Option<(bool, String, usize)> {
    let mut pos = hash_index + 1;
    let is_inner = bytes.get(pos) == Some(&b'!');
    if is_inner {
        pos += 1;
    }
    pos = skip_whitespace(bytes, pos);
    if bytes.get(pos) != Some(&b'[') {
        return None;
    }
    pos = skip_whitespace(bytes, pos + 1);
    if bytes.get(pos..pos + 5) != Some(b"allow") {
        return None;
    }
    if bytes.get(pos + 5).copied().is_some_and(is_ident_continue) {
        return None;
    }
    pos = skip_whitespace(bytes, pos + 5);
    if bytes.get(pos) != Some(&b'(') {
        return None;
    }
    let start = pos + 1;
    let mut depth = 1usize;
    let mut cursor = start;
    while let Some(&b) = bytes.get(cursor) {
        match b {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    let args = bytes
                        .get(start..cursor)?
                        .iter()
                        .filter(|&&ch| !ch.is_ascii_whitespace())
                        .map(|&ch| char::from(ch))
                        .collect();
                    return Some((is_inner, args, cursor + 1));
                }
            }
            _ => {}
        }
        cursor += 1;
    }
    None
}

#[test]
fn file_and_directory_caps_are_enforced() {
    let root = workspace_root();
    let mut violations = Vec::new();
    for member in ["lh-core", "lh-cli"] {
        let src_dir = root.join(member).join("src");
        check_loc_cap(&root, &src_dir, MAX_PROD_LOC, &mut violations);
        check_dir_file_cap(&root, &src_dir, &mut violations);
    }
    for subdir in ["e2e/src", "e2e/tests"] {
        let dir = root.join(subdir);
        check_loc_cap(&root, &dir, MAX_E2E_LOC, &mut violations);
        check_dir_file_cap(&root, &dir, &mut violations);
    }
    assert!(
        violations.is_empty(),
        "File LOC or directory file-count cap violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn production_crates_have_no_generic_bucket_modules() {
    let root = workspace_root();
    let mut violations = Vec::new();
    for member in ["lh-core", "lh-cli"] {
        check_generic_bucket_names(&root, &root.join(member).join("src"), &mut violations);
    }
    assert!(
        violations.is_empty(),
        "Generic bucket module names are forbidden:\n{}",
        violations.join("\n")
    );
}

#[test]
fn production_crates_have_no_allow_sprawl() {
    let root = workspace_root();
    let mut violations = Vec::new();
    for member in ["lh-core", "lh-cli"] {
        let mut files = Vec::new();
        collect_rust_files(&root.join(member).join("src"), &mut files);
        files.sort();
        for path in files {
            let text = fs::read_to_string(&path).expect("readable Rust source file");
            let rel = relative_path(&root, &path);
            for (line, detail) in find_allow_violations(&text) {
                violations.push(format!("{rel}:{line}: {detail}"));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "Forbidden #[allow(...)] attributes in production crates:\n{}",
        violations.join("\n")
    );
}
