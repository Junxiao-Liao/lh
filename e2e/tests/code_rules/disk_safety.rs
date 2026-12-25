use std::fs;

use super::{collect_rust_files, relative_path, strip_strings, workspace_root};

const APPROVED_FS_WRITE_FILES: &[&str] = &[
    "lh-core/src/project_state/atomic_write.rs",
    "lh-core/src/project_state/staging.rs",
    "lh-core/src/project_state/upgrade_lock.rs",
    "lh-core/src/sandbox/prepare.rs",
    "lh-core/src/sandbox/session_sandbox/boot.rs",
    "lh-core/src/session_debug_log/log_writer.rs",
    "lh-core/src/store/bounded_spool.rs",
    "lh-core/src/store/connect.rs",
    "lh-core/src/store/database_use_lock.rs",
    "lh-core/src/store/lease/file_lock.rs",
    "lh-core/src/store/maintenance/inspect.rs",
    "lh-core/src/tools/host_processes/process_record.rs",
    "lh-cli/src/ext/official/mod.rs",
    "lh-cli/src/terminal/crash_log.rs",
    "lh-cli/src/update/archive.rs",
    "lh-cli/src/update/fetch.rs",
];

const APPROVED_FILE_FLUSH_FILES: &[&str] = &[
    "lh-core/src/project_state/atomic_write.rs",
    "lh-core/src/session_debug_log/log_writer.rs",
    "lh-core/src/store/bounded_spool.rs",
    "lh-core/src/store/connect.rs",
    "lh-cli/src/terminal/crash_log.rs",
    "lh-cli/src/update/archive.rs",
    "lh-cli/src/update/fetch.rs",
];

const APPROVED_TEMP_DIR_FILES: &[&str] = &["lh-core/src/project_state/staging.rs"];

#[test]
fn filesystem_writes_and_flushes_stay_in_approved_modules() {
    let root = workspace_root();
    let direct_write = regex::Regex::new(
        r"\b(?:std::fs::write|fs::write|tokio::fs::write|OpenOptions|File::create)\b",
    )
    .expect("direct write regex");
    let file_flush = regex::Regex::new(
        r"\.(?:sync_all|sync_data)\s*\(|\b(?:File::flush|file\.flush|writer\.flush)\s*\(",
    )
    .expect("flush regex");
    let temp_dir_call = regex::Regex::new(r"\btemp_dir\s*\(").expect("temp_dir regex");
    let create_dir_call =
        regex::Regex::new(r"\bcreate_dir(?:_all)?\s*\(").expect("create_dir regex");

    let mut violations = Vec::new();
    for member in ["lh-core", "lh-cli"] {
        let mut files = Vec::new();
        collect_rust_files(&root.join(member).join("src"), &mut files);
        files.sort();
        for path in files {
            let rel = relative_path(&root, &path);
            let text = fs::read_to_string(&path).expect("readable source file");
            let stripped = strip_strings(&text);

            if !APPROVED_FS_WRITE_FILES.contains(&rel.as_str()) {
                for (index, line) in stripped.lines().enumerate() {
                    if let Some(matched) = direct_write.find(line) {
                        violations.push(format!(
                            "{rel}:{}: direct filesystem write `{}` outside approved modules",
                            index + 1,
                            matched.as_str()
                        ));
                    }
                }
            }

            if !APPROVED_FILE_FLUSH_FILES.contains(&rel.as_str()) {
                for (index, line) in stripped.lines().enumerate() {
                    if let Some(matched) = file_flush.find(line) {
                        violations.push(format!(
                            "{rel}:{}: raw flush/sync `{}` outside approved modules",
                            index + 1,
                            matched.as_str()
                        ));
                    }
                }
            }

            if !APPROVED_TEMP_DIR_FILES.contains(&rel.as_str())
                && temp_dir_call.is_match(&stripped)
                && create_dir_call.is_match(&stripped)
            {
                violations.push(format!(
                    "{rel}: unmanaged temp_dir directory creation outside staging helpers"
                ));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Disk-safety write-boundary violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn sqlite_builders_enforce_wal_limits_and_checkpoints() {
    let root = workspace_root();
    let mut files = Vec::new();
    collect_rust_files(&root.join("lh-core").join("src"), &mut files);
    files.sort();
    let mut violations = Vec::new();

    for path in files {
        let rel = relative_path(&root, &path);
        let text = fs::read_to_string(&path).expect("readable lh-core source file");
        let builds_sqlite =
            text.contains("toasty_driver_turso::Turso::file") || text.contains("turso::Builder");
        if builds_sqlite
            && (!text.contains("journal_size_limit") || !text.contains("wal_autocheckpoint"))
        {
            violations.push(format!(
                "{rel}: SQLite connection builder must set journal_size_limit and wal_autocheckpoint"
            ));
        }
    }

    let connect_text =
        fs::read_to_string(root.join("lh-core/src/store/connect.rs")).expect("connect.rs");
    for required in [
        "PRAGMA journal_size_limit",
        "PRAGMA wal_autocheckpoint",
        "PRAGMA wal_checkpoint(TRUNCATE)",
        "PRAGMA incremental_vacuum",
    ] {
        if !connect_text.contains(required) {
            violations.push(format!(
                "lh-core/src/store/connect.rs: missing required `{required}`"
            ));
        }
    }

    for shutdown_file in [
        "lh-core/src/store/lease/manager/lifecycle.rs",
        "lh-core/src/store/session_database.rs",
    ] {
        let text = fs::read_to_string(root.join(shutdown_file)).expect("shutdown file");
        if !text.contains("checkpoint_wal_truncate") {
            violations.push(format!(
                "{shutdown_file}: clean shutdown path must invoke checkpoint_wal_truncate"
            ));
        }
    }

    assert!(
        violations.is_empty(),
        "SQLite hygiene violations:\n{}",
        violations.join("\n")
    );
}
