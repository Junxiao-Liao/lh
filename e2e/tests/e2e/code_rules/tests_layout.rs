use std::fs;
use std::path::Path;

use super::{collect_rust_files, strip_strings, workspace_root};

fn find_unit_test_attributes(text: &str) -> Vec<(usize, &'static str)> {
    let stripped = strip_strings(text);
    let mut violations = Vec::new();
    for (index, line) in stripped.lines().enumerate() {
        let compact: String = line.chars().filter(|ch| !ch.is_whitespace()).collect();
        if compact.contains("#[cfg(test)]") || compact.contains("#[cfg_attr(test,") {
            violations.push((index + 1, "cfg(test) attribute"));
        }
        if compact.contains("#[test]") || compact.contains("::test]") {
            violations.push((index + 1, "test attribute"));
        }
    }
    violations
}

fn read_target_text(
    entry_file: &Path,
    feature_dir: Option<&Path>,
    violations: &mut Vec<String>,
) -> String {
    let mut combined = fs::read_to_string(entry_file).expect("readable E2E test file");
    if let Some(dir) = feature_dir {
        let mut files = Vec::new();
        for item in fs::read_dir(dir).expect("readable feature test dir") {
            let path = item.expect("readable entry").path();
            if path.is_dir() || path.extension().is_none_or(|ext| ext != "rs") {
                violations.push(format!(
                    "{}: feature test directory must contain only .rs files",
                    path.display()
                ));
                continue;
            }
            files.push(path);
        }
        files.sort();
        for file in files {
            combined.push('\n');
            combined.push_str(&fs::read_to_string(&file).expect("readable E2E submodule"));
        }
    }
    combined
}

#[test]
fn workspace_contains_no_unit_tests_or_non_e2e_targets() {
    let root = workspace_root();
    let mut violations = Vec::new();

    for member in ["lh-core", "lh-cli", "e2e"] {
        let mut src_files = Vec::new();
        collect_rust_files(&root.join(member).join("src"), &mut src_files);
        src_files.sort();
        for path in src_files {
            let text = fs::read_to_string(&path).expect("readable src file");
            for (line, kind) in find_unit_test_attributes(&text) {
                violations.push(format!(
                    "{}:{line}: {kind} forbidden under src/",
                    path.display()
                ));
            }
        }
    }

    for member in ["lh-core", "lh-cli"] {
        let tests_dir = root.join(member).join("tests");
        if tests_dir.exists() {
            violations.push(format!(
                "{}: test targets must live under e2e/tests",
                tests_dir.display()
            ));
        }
    }

    let all_tests_dir = root.join("e2e").join("tests");
    let targets: Vec<_> = fs::read_dir(&all_tests_dir)
        .expect("readable e2e/tests")
        .map(|entry| entry.expect("readable entry").file_name())
        .collect();
    if targets != ["e2e"] {
        violations.push(format!(
            "{}: all E2E tests belong to the one target e2e, not {targets:?}",
            all_tests_dir.display()
        ));
    }

    let e2e_tests_dir = all_tests_dir.join("e2e");
    for entry in fs::read_dir(&e2e_tests_dir).expect("readable e2e/tests/e2e") {
        let path = entry.expect("readable entry").path();
        if path.is_dir() {
            let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
                violations.push(format!("{}: non-UTF-8 test directory", path.display()));
                continue;
            };
            let root_file = e2e_tests_dir.join(format!("{name}.rs"));
            if !root_file.is_file() {
                violations.push(format!(
                    "{}: feature test directory requires matching {}",
                    path.display(),
                    root_file.display()
                ));
            }
            continue;
        }
        if path.file_name().is_some_and(|name| name == "main.rs") {
            continue;
        }
        if path.extension().is_none_or(|ext| ext != "rs") {
            violations.push(format!(
                "{}: unexpected non-Rust test entry under e2e/tests",
                path.display()
            ));
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("");
        let candidate_dir = e2e_tests_dir.join(stem);
        let feature_dir = candidate_dir.is_dir().then_some(candidate_dir.as_path());
        let text = read_target_text(&path, feature_dir, &mut violations);
        if !text.contains("#[test]") && !text.contains("#[tokio::test]") {
            violations.push(format!(
                "{}: test module contains no test function",
                path.display()
            ));
        }
        let drives_binary = text.contains("lh_e2e::lh_bin()")
            || text.contains("TestFixture")
            || text.contains("AcpClient")
            || text.contains("binary()");
        if path.file_name().is_none_or(|name| name != "code_rules.rs") && !drives_binary {
            violations.push(format!(
                "{}: E2E tests must drive the compiled lh binary",
                path.display()
            ));
        }
    }

    assert!(
        violations.is_empty(),
        "Unit tests and non-E2E test targets are forbidden across lh:\n{}",
        violations.join("\n")
    );
}
