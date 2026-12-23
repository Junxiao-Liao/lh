use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use super::{collect_rust_files, workspace_root};

fn crate_source_text(root: &Path, member: &str) -> String {
    let mut files = Vec::new();
    collect_rust_files(&root.join(member).join("src"), &mut files);
    files.sort();
    let mut text = String::new();
    for path in files {
        text.push_str(&fs::read_to_string(&path).expect("readable source file"));
        text.push('\n');
    }
    text
}

fn locale_keys(locale_dir: &Path) -> BTreeMap<String, String> {
    let mut keys = BTreeMap::new();
    for entry in fs::read_dir(locale_dir).expect("readable locale directory") {
        let path = entry.expect("readable entry").path();
        let name = path
            .file_name()
            .expect("file name")
            .to_string_lossy()
            .into_owned();
        if !name.ends_with(".en.toml") {
            panic!("locale file {name} must be named <domain>.en.toml");
        }
        let content = fs::read_to_string(&path).expect("readable locale file");
        let table: toml::Table = content
            .parse()
            .unwrap_or_else(|error| panic!("invalid locale {name}: {error}"));
        for (key, _) in table.into_iter().filter(|(key, _)| !key.starts_with('_')) {
            assert!(
                keys.insert(key.clone(), name.clone()).is_none(),
                "duplicate locale key {key:?} in {name}"
            );
        }
    }
    keys
}

#[test]
fn locale_keys_match_source_references() {
    let root = workspace_root();
    let mut violations = Vec::new();
    let literal = regex::Regex::new(r#"\b(?:t!\s*|tr)\(\s*"([a-z][a-z0-9_.]+)""#)
        .expect("literal locale reference pattern");
    let constant = regex::Regex::new(r#"\bconst\s+[A-Z0-9_]+\s*:\s*&str\s*=\s*"([^"]+)""#)
        .expect("locale constant pattern");
    for member in ["lh-core", "lh-cli"] {
        let crate_dir = root.join(member);
        let source = crate_source_text(&root, member);
        let keys = locale_keys(&crate_dir.join("locales/en"));
        for key in keys.keys() {
            let quoted = format!("\"{key}\"");
            if !source.contains(&quoted) {
                violations.push(format!("{member}: unused locale key {key:?}"));
            }
        }
        for capture in literal.captures_iter(&source) {
            let key = &capture[1];
            if !keys.contains_key(key) {
                violations.push(format!("{member}: missing locale key {key:?}"));
            }
        }
        let mut files = Vec::new();
        collect_rust_files(&crate_dir.join("src"), &mut files);
        for path in files {
            if !path.file_name().is_some_and(|name| name == "strings.rs") {
                continue;
            }
            let content = fs::read_to_string(&path).expect("readable strings module");
            for capture in constant.captures_iter(&content) {
                let key = &capture[1];
                if !keys.contains_key(key) {
                    violations.push(format!("{}: missing locale key {key:?}", path.display()));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "locale key violations:\n{}",
        violations.join("\n")
    );
}
