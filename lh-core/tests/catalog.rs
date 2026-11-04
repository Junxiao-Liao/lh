#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{collections::BTreeSet, fs, path::Path};

fn catalog_keys() -> BTreeSet<String> {
    let catalog = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("locales/en.toml"))
        .expect("read the message catalog");
    catalog
        .lines()
        .filter_map(|line| line.strip_prefix('"'))
        .filter_map(|line| line.split('"').next())
        .map(str::to_owned)
        .collect()
}

fn source_keys() -> BTreeSet<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut pending = vec![root];
    let mut keys = BTreeSet::new();
    while let Some(path) = pending.pop() {
        if path.is_dir() {
            for entry in fs::read_dir(&path).expect("read a source directory") {
                pending.push(entry.expect("read a source entry").path());
            }
            continue;
        }
        let source = fs::read_to_string(&path).expect("read a source file");
        let owns_constants = path.file_name().is_some_and(|name| name == "strings.rs");
        let lines: Vec<&str> = source.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            if owns_constants && line.contains("const ") && line.contains(": &str") {
                let key = quoted_literals(line).first().copied().or_else(|| {
                    lines
                        .get(index + 1)
                        .and_then(|next| quoted_literals(next).first().copied())
                });
                if let Some(key) = key {
                    keys.insert(key.to_owned());
                }
            }
            keys.extend(macro_literals(line).into_iter().map(str::to_owned));
        }
    }
    keys
}

fn quoted_literals(line: &str) -> Vec<&str> {
    line.split('"').skip(1).step_by(2).collect()
}

fn macro_literals(line: &str) -> Vec<&str> {
    let mut keys = Vec::new();
    let mut rest = line;
    while let Some(position) = rest.find("t!(\"") {
        let preceded_by_identifier = rest[..position]
            .chars()
            .next_back()
            .is_some_and(|character| character.is_alphanumeric() || character == '_');
        let after = &rest[position + 4..];
        if !preceded_by_identifier && let Some(&key) = quoted_literals(after).first() {
            keys.push(key);
        }
        rest = after;
    }
    keys
}

#[test]
fn the_catalog_and_the_code_agree() {
    let catalog = catalog_keys();
    let code = source_keys();
    let missing: Vec<_> = code.difference(&catalog).collect();
    let unused: Vec<_> = catalog.difference(&code).collect();
    assert!(
        missing.is_empty(),
        "keys used in code but absent from the catalog: {missing:?}"
    );
    assert!(unused.is_empty(), "catalog keys no code uses: {unused:?}");
}
