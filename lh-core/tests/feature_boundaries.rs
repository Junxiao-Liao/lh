//! The feature-boundary matrix. A feature reaches another feature only
//! through a capability the composition root hands it or the owner's store
//! API, never through internals or data types: shared data types live in
//! `store`, and `bootstrap` is the only module allowed to import every
//! feature. The table below is the single registration point for a new
//! cross-feature capability; any import not listed here fails this check.
//! The rule lives in `docs/generated/development.md#code` (the boundary
//! matrix test). Unit-test modules are exempt: they are not production
//! edges.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

const ALLOWED: &[(&str, &str, &str)] = &[
    ("request_construction", "session", "EntryTree"),
    ("request_construction", "session", "entry_text"),
    ("request_construction", "tools", "payload_tool_call"),
    ("request_construction", "tools", "payload_tool_result"),
    ("request_construction", "tools", "render_tool_result"),
    ("session", "provider", "Provider"),
    ("session", "request_construction", "build"),
    ("session", "tools", "Answerer"),
    ("session", "tools", "ApprovalGate"),
    ("session", "tools", "Approver"),
    ("session", "tools", "OutputRecorder"),
    ("session", "tools", "ProjectGrantStore"),
    ("session", "tools", "Reviewer"),
    ("session", "tools", "Tool"),
    ("session", "tools", "ToolCallContext"),
    ("session", "tools", "ToolRegistry"),
    ("session", "tools", "lost_tool_result"),
    ("session", "tools", "payload_tool_call"),
    ("session", "tools", "payload_tool_result"),
    ("session", "tools", "tool_call_payload"),
    ("session", "tools", "tool_result_payload"),
    ("tools", "configuration", "Configuration"),
    ("tools", "configuration", "ConfigurationKey"),
    ("tools", "configuration", "KeyEntry"),
    ("tools", "session", "EntryTree"),
];

const SHARED: &[&str] = &["store", "project_state"];
const COMPOSITION_ROOT: &[&str] = &["lib", "bootstrap"];

fn source_files() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rust_files(&root, &mut files);
    files
}

fn collect_rust_files(directory: &Path, files: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(directory).expect("the src directory is readable");
    for entry in entries {
        let path = entry.expect("a readable entry").path();
        if path.is_dir() {
            collect_rust_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

fn feature_of(path: &Path) -> String {
    let relative = path
        .strip_prefix(Path::new(env!("CARGO_MANIFEST_DIR")).join("src"))
        .expect("a path under src");
    let first = relative
        .components()
        .next()
        .expect("a non-empty path")
        .as_os_str()
        .to_string_lossy()
        .to_string();
    match first.strip_suffix(".rs") {
        Some(stem) => stem.to_string(),
        None => first,
    }
}

fn production_text(path: &Path) -> String {
    let text = fs::read_to_string(path).expect("a readable source file");
    match text.find("#[cfg(test)]") {
        Some(cut) => text[..cut].to_string(),
        None => text,
    }
}

fn imports(text: &str) -> Vec<String> {
    let mut imports = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("use crate::") {
        rest = &rest[start + "use crate::".len()..];
        let Some(end) = rest.find(';') else {
            break;
        };
        collect_items(&rest[..end], &mut imports);
        rest = &rest[end..];
    }
    imports
}

fn collect_items(target: &str, imports: &mut Vec<String>) {
    if let Some(body) = target
        .strip_prefix('{')
        .and_then(|body| body.strip_suffix('}'))
    {
        collect_group("", body, imports);
    } else if let Some(index) = target.find("::{") {
        let prefix = &target[..index];
        let body = target[index + 3..]
            .strip_suffix('}')
            .expect("a closed group");
        collect_group(prefix, body, imports);
    } else {
        imports.push(target.to_string());
    }
}

fn collect_group(prefix: &str, body: &str, imports: &mut Vec<String>) {
    let mut depth = 0;
    let mut part = String::new();
    for character in body.chars() {
        match character {
            '{' => {
                depth += 1;
                part.push(character);
            }
            '}' => {
                depth -= 1;
                part.push(character);
            }
            ',' if depth == 0 => {
                push_part(prefix, &part, imports);
                part.clear();
            }
            _ => part.push(character),
        }
    }
    push_part(prefix, &part, imports);
}

fn push_part(prefix: &str, part: &str, imports: &mut Vec<String>) {
    let part = part.trim();
    if part.is_empty() {
        return;
    }
    if prefix.is_empty() {
        collect_items(part, imports);
    } else {
        collect_items(&format!("{prefix}::{part}"), imports);
    }
}

fn edge(item: &str) -> Option<(String, String, String)> {
    let segments: Vec<&str> = item
        .split("::")
        .filter(|segment| !segment.is_empty())
        .collect();
    let destination = segments.first()?.to_string();
    let leaf = segments.last()?.to_string();
    Some((destination, leaf, item.to_string()))
}

#[test]
fn every_cross_feature_import_is_a_listed_capability_or_store_api() {
    let mut violations = Vec::new();
    for path in source_files() {
        let source = feature_of(&path);
        for item in imports(&production_text(&path)) {
            let Some((destination, leaf, _)) = edge(&item) else {
                continue;
            };
            if destination == source {
                continue;
            }
            if destination == "bootstrap" {
                violations.push(format!(
                    "{} imports {}::{}: features never import the composition root",
                    path.display(),
                    destination,
                    leaf
                ));
                continue;
            }
            if COMPOSITION_ROOT.contains(&source.as_str()) {
                continue;
            }
            if SHARED.contains(&destination.as_str()) {
                continue;
            }
            if ALLOWED
                .iter()
                .any(|(allowed_source, allowed_destination, allowed_leaf)| {
                    *allowed_source == source
                        && *allowed_destination == destination
                        && *allowed_leaf == leaf
                })
            {
                continue;
            }
            violations.push(format!(
                "{} imports {}::{}: not in the boundary matrix; a new capability is one \
                 table entry, and a shared data type belongs in store",
                path.display(),
                destination,
                leaf
            ));
        }
    }
    assert!(
        violations.is_empty(),
        "feature-boundary violations:\n{}",
        violations.join("\n")
    );
}
