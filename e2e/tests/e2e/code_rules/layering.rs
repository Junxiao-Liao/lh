use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use super::{collect_rust_files, is_ident_continue, relative_path, strip_strings, workspace_root};

fn lh_core_tier(module: &str) -> Option<u8> {
    match module {
        "prompts" | "project_state" | "store" | "configuration" | "lua" | "skills"
        | "extension_trust" | "session_goal" | "session_plan" | "entry_tree"
        | "input_admission" | "diagnostics" | "log_database" | "cpu_profile" => Some(0),
        "provider" | "session_events" => Some(1),
        "tools"
        | "sandbox"
        | "mcp"
        | "extensions"
        | "agents"
        | "compaction"
        | "request_construction"
        | "dynamic_workflows" => Some(2),
        "session" => Some(3),
        "bootstrap" => Some(4),
        _ => None,
    }
}

fn is_ident_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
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

fn read_ident(bytes: &[u8], start: usize) -> Option<(String, usize)> {
    if !bytes.get(start).copied().is_some_and(is_ident_start) {
        return None;
    }
    let mut end = start + 1;
    while bytes.get(end).copied().is_some_and(is_ident_continue) {
        end += 1;
    }
    let ident = bytes
        .get(start..end)?
        .iter()
        .map(|&b| char::from(b))
        .collect();
    Some((ident, end))
}

fn collect_braced_first_segments(bytes: &[u8], open_brace: usize, out: &mut Vec<String>) {
    let mut index = open_brace + 1;
    let mut depth = 1usize;
    let mut expect_segment = true;
    while let Some(&b) = bytes.get(index) {
        match b {
            b'{' => {
                depth += 1;
                expect_segment = false;
                index += 1;
            }
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return;
                }
                index += 1;
            }
            b',' if depth == 1 => {
                expect_segment = true;
                index += 1;
            }
            _ if depth == 1 && expect_segment && is_ident_start(b) => {
                if let Some((ident, next)) = read_ident(bytes, index) {
                    if !matches!(ident.as_str(), "self" | "super" | "crate") {
                        out.push(ident);
                    }
                    expect_segment = false;
                    index = next;
                } else {
                    index += 1;
                }
            }
            _ => {
                if depth == 1 && !b.is_ascii_whitespace() {
                    expect_segment = false;
                }
                index += 1;
            }
        }
    }
}

fn extract_prefixed_modules(text: &str, prefix: &str) -> Vec<String> {
    let stripped = strip_strings(text);
    let bytes = stripped.as_bytes();
    let prefix_bytes = prefix.as_bytes();
    let mut modules = Vec::new();
    let mut index = 0usize;

    while index + prefix_bytes.len() <= bytes.len() {
        let boundary_ok =
            index == 0 || !bytes.get(index - 1).copied().is_some_and(is_ident_continue);
        if boundary_ok && bytes.get(index..index + prefix_bytes.len()) == Some(prefix_bytes) {
            let pos = skip_whitespace(bytes, index + prefix_bytes.len());
            if bytes.get(pos) == Some(&b'{') {
                collect_braced_first_segments(bytes, pos, &mut modules);
            } else if let Some((ident, next)) = read_ident(bytes, pos) {
                modules.push(ident);
                index = next;
                continue;
            }
            index = pos + 1;
            continue;
        }
        index += 1;
    }

    modules
}

fn top_level_module(core_src: &Path, path: &Path) -> Option<String> {
    let rel = relative_path(core_src, path);
    let first = rel.split('/').next()?;
    let module = first.strip_suffix(".rs").unwrap_or(first);
    if module == "lib" {
        None
    } else {
        Some(module.to_owned())
    }
}

fn detect_cycles(graph: &BTreeMap<String, BTreeSet<String>>) -> Vec<String> {
    let mut state: BTreeMap<String, u8> = BTreeMap::new();
    let mut stack = Vec::new();
    let mut cycles = BTreeSet::new();
    for node in graph.keys() {
        if state.get(node).copied().unwrap_or(0) == 0 {
            dfs_cycles(node, graph, &mut state, &mut stack, &mut cycles);
        }
    }
    cycles.into_iter().collect()
}

fn dfs_cycles(
    node: &str,
    graph: &BTreeMap<String, BTreeSet<String>>,
    state: &mut BTreeMap<String, u8>,
    stack: &mut Vec<String>,
    cycles: &mut BTreeSet<String>,
) {
    state.insert(node.to_owned(), 1);
    stack.push(node.to_owned());
    if let Some(targets) = graph.get(node) {
        for target in targets {
            match state.get(target).copied().unwrap_or(0) {
                0 => dfs_cycles(target, graph, state, stack, cycles),
                1 => {
                    if let Some(pos) = stack.iter().position(|item| item == target) {
                        let mut path: Vec<String> = stack
                            .get(pos..)
                            .map_or_default(<[std::string::String]>::to_vec);
                        path.push(target.clone());
                        cycles.insert(path.join(" -> "));
                    }
                }
                _ => {}
            }
        }
    }
    stack.pop();
    state.insert(node.to_owned(), 2);
}

#[test]
fn lh_core_layering_is_acyclic_and_downward() {
    let root = workspace_root();
    let core_src = root.join("lh-core").join("src");
    let mut files = Vec::new();
    collect_rust_files(&core_src, &mut files);
    files.sort();

    let mut graph: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut violations = Vec::new();

    for path in files {
        let Some(src_mod) = top_level_module(&core_src, &path) else {
            continue;
        };
        let Some(src_tier) = lh_core_tier(&src_mod) else {
            violations.push(format!(
                "unmapped lh-core module {src_mod:?}; assign a tier in code_rules/layering.rs"
            ));
            continue;
        };
        let text = fs::read_to_string(&path).expect("readable lh-core source file");
        let entry = graph.entry(src_mod.clone()).or_default();
        for dst_mod in extract_prefixed_modules(&text, "crate::") {
            if dst_mod == src_mod || dst_mod == "api" {
                continue;
            }
            let Some(dst_tier) = lh_core_tier(&dst_mod) else {
                violations.push(format!(
                    "{}: unknown target module crate::{dst_mod}",
                    relative_path(&root, &path)
                ));
                continue;
            };
            entry.insert(dst_mod.clone());
            if src_tier < dst_tier {
                violations.push(format!(
                    "{}: upward edge {src_mod} (T{src_tier}) -> {dst_mod} (T{dst_tier})",
                    relative_path(&root, &path)
                ));
            }
        }
    }

    for cycle in detect_cycles(&graph) {
        violations.push(format!("dependency cycle detected: {cycle}"));
    }

    assert!(
        violations.is_empty(),
        "lh-core layering violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn lh_cli_only_imports_lh_core_api_and_bootstrap() {
    let root = workspace_root();
    let mut files = Vec::new();
    collect_rust_files(&root.join("lh-cli").join("src"), &mut files);
    files.sort();

    let mut violations = Vec::new();
    for path in files {
        let text = fs::read_to_string(&path).expect("readable lh-cli source file");
        let rel = relative_path(&root, &path);
        for module in extract_prefixed_modules(&text, "lh_core::") {
            if !matches!(module.as_str(), "api" | "bootstrap") {
                violations.push(format!(
                    "{rel}: forbidden import lh_core::{module}; use lh_core::api::* or lh_core::bootstrap"
                ));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "lh-cli crate-boundary violations:\n{}",
        violations.join("\n")
    );
}
