use std::fs;

use super::{
    collect_rust_files, extract_string_literals, relative_path, strip_strings, workspace_root,
};

const LEGACY_AGENTS_ALLOWED: &str = "lh-core/src/project_state/legacy_read_only.rs";
const LEGACY_ROOT_ALLOWED_PREFIX: &str = "lh-core/src/project_state/roots/";
const TX_ALLOWED_PREFIX: &str = "lh-core/src/store/";

#[test]
fn storage_path_literals_stay_inside_boundary_modules() {
    let root = workspace_root();
    let mut violations = Vec::new();
    for member in ["lh-core", "lh-cli"] {
        let mut files = Vec::new();
        collect_rust_files(&root.join(member).join("src"), &mut files);
        files.sort();
        for path in files {
            let rel = relative_path(&root, &path);
            let text = fs::read_to_string(&path).expect("readable source file");
            for (line, literal) in extract_string_literals(&text) {
                if literal.contains(".agents") && rel != LEGACY_AGENTS_ALLOWED {
                    violations.push(format!(
                        "{rel}:{line}: raw .agents literal forbidden outside {LEGACY_AGENTS_ALLOWED}"
                    ));
                }
                if literal.contains("local/share/lh")
                    && !rel.starts_with(LEGACY_ROOT_ALLOWED_PREFIX)
                {
                    violations.push(format!(
                        "{rel}:{line}: raw .local/share/lh literal forbidden outside {LEGACY_ROOT_ALLOWED_PREFIX}"
                    ));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "Raw storage path literal violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn transactions_stay_inside_store_with_immediate_mode() {
    let root = workspace_root();
    let tx_call = regex::Regex::new(r"\.transaction(?:_builder)?\s*\(").expect("tx regex");
    let mut files = Vec::new();
    collect_rust_files(&root.join("lh-core").join("src"), &mut files);
    files.sort();
    let mut violations = Vec::new();

    for path in files {
        let rel = relative_path(&root, &path);
        if rel.starts_with(TX_ALLOWED_PREFIX) {
            continue;
        }
        let text = fs::read_to_string(&path).expect("readable lh-core source file");
        let stripped = strip_strings(&text);
        if tx_call.is_match(&stripped) {
            violations.push(format!(
                "{rel}: raw .transaction() call forbidden outside {TX_ALLOWED_PREFIX}; use begin_write_tx"
            ));
        }
        for (line, literal) in extract_string_literals(&text) {
            let upper = literal.to_ascii_uppercase();
            if upper.contains("BEGIN TRANSACTION")
                || upper.contains("BEGIN DEFERRED")
                || upper.contains("BEGIN IMMEDIATE")
            {
                violations.push(format!(
                    "{rel}:{line}: raw SQL BEGIN transaction forbidden outside {TX_ALLOWED_PREFIX}"
                ));
            }
        }
    }

    let connect_path = root.join("lh-core/src/store/connect.rs");
    let connect_text = fs::read_to_string(&connect_path).expect("readable connect.rs");
    if !connect_text.contains("TransactionMode::Immediate") {
        violations.push(
            "lh-core/src/store/connect.rs: begin_write_tx must enforce TransactionMode::Immediate"
                .to_owned(),
        );
    }

    assert!(
        violations.is_empty(),
        "Transaction boundary violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn lh_core_contains_no_stdout_or_debug_print_macros() {
    let root = workspace_root();
    let core_macros = regex::Regex::new(r"\b(?:eprintln|println|dbg)!\s*\(").expect("macro regex");
    let cli_dbg = regex::Regex::new(r"\bdbg!\s*\(").expect("dbg regex");
    let mut violations = Vec::new();

    let mut core_files = Vec::new();
    collect_rust_files(&root.join("lh-core").join("src"), &mut core_files);
    core_files.sort();
    for path in core_files {
        let rel = relative_path(&root, &path);
        let text = fs::read_to_string(&path).expect("readable lh-core source file");
        let stripped = strip_strings(&text);
        for (index, line) in stripped.lines().enumerate() {
            if core_macros.is_match(line) {
                violations.push(format!(
                    "{rel}:{}: println!/eprintln!/dbg! forbidden in lh-core",
                    index + 1
                ));
            }
        }
    }

    let mut cli_files = Vec::new();
    collect_rust_files(&root.join("lh-cli").join("src"), &mut cli_files);
    cli_files.sort();
    for path in cli_files {
        let rel = relative_path(&root, &path);
        let text = fs::read_to_string(&path).expect("readable lh-cli source file");
        let stripped = strip_strings(&text);
        for (index, line) in stripped.lines().enumerate() {
            if cli_dbg.is_match(line) {
                violations.push(format!("{rel}:{}: dbg! forbidden in lh-cli", index + 1));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Stdout/debug print macro violations:\n{}",
        violations.join("\n")
    );
}
