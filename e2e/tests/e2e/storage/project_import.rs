use lh_e2e::failure_details::ShownCommand;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Output,
};

use lh_e2e::fixtures::{TestFixture, execute_statements_without_checkpoint, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, request_system_text};
use serde_json::Value;

const SELECT_MODEL: &str = "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('model', 'mock/m1', 1)";
const READ_MODEL: &str = "SELECT value FROM configuration WHERE key = 'model'";

fn write_ahead_log(database: &Path) -> PathBuf {
    let mut name = database.as_os_str().to_os_string();
    name.push("-wal");
    PathBuf::from(name)
}

fn start_mock(fixture: &TestFixture) -> MockLlmServer {
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "old project settings used".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    server
}

fn seed_old_project_state(fixture: &TestFixture) -> PathBuf {
    let old_database = fixture.root.join(".agents").join("config.db");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        fixture.ensure_databases_initialized();
        execute_statements_without_checkpoint(&fixture.project_config_db(), &[SELECT_MODEL]).await;
    });
    fs::create_dir_all(old_database.parent().unwrap()).unwrap();
    fs::copy(fixture.project_config_db(), &old_database).unwrap();
    fs::copy(
        write_ahead_log(&fixture.project_config_db()),
        write_ahead_log(&old_database),
    )
    .unwrap();
    fs::remove_dir_all(fixture.project_paths().root()).unwrap();
    assert!(
        fs::metadata(write_ahead_log(&old_database)).unwrap().len() > 0,
        "the old setting must still be in the write-ahead log"
    );

    let old_entries = fixture.root.join(".agents").join("memory").join("entries");
    fs::create_dir_all(&old_entries).unwrap();
    fs::write(
        old_entries.join("old-fact.md"),
        "---\ntitle: Old fact\ntype: decision\nhook: OLD_PROJECT_FACT\ncreated: 2026-01-02\nupdated: 2026-01-02\nsource: user\n---\n\nOLD_FACT_BODY\n",
    )
    .unwrap();
    old_database
}

fn old_files(fixture: &TestFixture) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut pending = vec![fixture.root.join(".agents")];
    let mut files = BTreeMap::new();
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                files.insert(path.clone(), fs::read(&path).unwrap());
            }
        }
    }
    files
}

fn run_with_old_settings(fixture: &TestFixture) -> Output {
    fixture
        .command(&["exec", "--json", "use the old project settings"])
        .shown_output()
        .unwrap()
}

fn assert_old_settings_used(fixture: &TestFixture, output: &Output) {
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["final_text"], "old project settings used");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    assert_eq!(
        runtime.block_on(query_strings(&fixture.project_config_db(), READ_MODEL)),
        vec!["mock/m1".to_owned()]
    );
}

#[test]
fn first_open_imports_old_project_settings_that_were_never_checkpointed() {
    let fixture = TestFixture::new("project-import-wal");
    let server = start_mock(&fixture);
    seed_old_project_state(&fixture);
    let before = old_files(&fixture);

    let output = run_with_old_settings(&fixture);
    assert_old_settings_used(&fixture, &output);
    assert!(
        request_system_text(&server.recorded_json_requests()[0]).contains("OLD_PROJECT_FACT"),
        "the old project memory was not imported"
    );
    assert_eq!(
        old_files(&fixture),
        before,
        "the old project directory must stay untouched"
    );
}

#[cfg(unix)]
#[test]
fn failed_project_import_is_reported_and_retried_on_the_next_open() {
    use std::os::unix::fs::PermissionsExt as _;

    let fixture = TestFixture::new("project-import-retry");
    let _server = start_mock(&fixture);
    let old_database = seed_old_project_state(&fixture);
    let old_log = write_ahead_log(&old_database);
    fs::set_permissions(&old_log, fs::Permissions::from_mode(0o000)).unwrap();
    let refused = run_with_old_settings(&fixture);
    fs::set_permissions(&old_log, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(!refused.status.success());
    let message = format!(
        "{}{}",
        String::from_utf8_lossy(&refused.stdout),
        String::from_utf8_lossy(&refused.stderr)
    );
    assert!(
        message.contains("could not import") && message.contains("config.db"),
        "message={message}"
    );
    assert!(!fixture.project_config_db().exists());

    let output = run_with_old_settings(&fixture);
    assert_old_settings_used(&fixture, &output);
}

#[cfg(unix)]
#[test]
fn project_with_an_old_directory_that_cannot_be_looked_into_still_opens() {
    use std::os::unix::fs::PermissionsExt as _;

    let fixture = TestFixture::new("project-import-foreign");
    let _server = start_mock(&fixture);
    fixture.configure_model_blocking("mock/m1");
    let old_directory = fixture.root.join(".agents");

    fs::write(&old_directory, "not a directory").unwrap();
    fixture.run_exec(&["--json", "open next to a file"]);
    fs::remove_file(&old_directory).unwrap();

    fs::create_dir(&old_directory).unwrap();
    fs::set_permissions(&old_directory, fs::Permissions::from_mode(0o000)).unwrap();
    let opened = run_with_old_settings(&fixture);
    fs::set_permissions(&old_directory, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        opened.status.success(),
        "stdout={}",
        String::from_utf8_lossy(&opened.stdout)
    );
}
