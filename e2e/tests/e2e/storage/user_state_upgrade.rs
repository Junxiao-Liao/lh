use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    process::Stdio,
};

use lh_e2e::fixtures::{TestFixture, execute_statements_without_checkpoint};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, request_tool_names};
use serde_json::Value;

const SELECT_MODEL: &str = "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('model', 'mock/m1', 1)";

fn old_user_root(fixture: &TestFixture) -> PathBuf {
    fixture.home.join(".local").join("share").join("lh")
}

fn move_tree_entry(from: &Path, to: &Path) {
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::rename(from, to)
        .unwrap_or_else(|error| panic!("move {} to {}: {error}", from.display(), to.display()));
}

fn move_database(from: &Path, to: &Path) {
    let sibling = |path: &Path, suffix: &str| {
        let mut name = path.as_os_str().to_os_string();
        name.push(suffix);
        PathBuf::from(name)
    };
    for suffix in ["", "-wal", "-shm"] {
        let source = sibling(from, suffix);
        if source.exists() {
            move_tree_entry(&source, &sibling(to, suffix));
        }
    }
}

fn log_in_to_mock(fixture: &TestFixture) {
    let mut login = fixture
        .command(&["login", "mock"])
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    login
        .stdin
        .take()
        .unwrap()
        .write_all(b"fixture-key\n")
        .unwrap();
    assert!(login.wait().unwrap().success());
}

fn write_custom_tool(fixture: &TestFixture) -> PathBuf {
    fixture.write_extension(
        "custom-tool-ext",
        "name = \"custom-tool\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n",
        "register_tool(\"custom_echo\", \"Custom echo\", { type = \"object\" }, function() return \"ok\" end)\n",
    )
}

fn seed_0_6_user_state(fixture: &TestFixture, base_url: &str) {
    fixture.suppress_official_extensions();
    let provider = fixture.write_extension(
        "custom-provider-ext",
        &format!(
            "name = \"custom-provider\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n\n[provider]\nid = \"mock\"\nbase_url = \"{base_url}\"\nformat = \"chat-completions\"\n[provider.auth]\nkind = \"api-key\"\n[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\n"
        ),
        "return {}\n",
    );
    fixture.install_extension(&provider, None);
    fixture.install_extension(&write_custom_tool(fixture), None);
    fixture.ensure_databases_initialized();
    log_in_to_mock(fixture);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(execute_statements_without_checkpoint(
        &fixture.global_config_db(),
        &[SELECT_MODEL],
    ));

    let roots = fixture.roots();
    let holding = fixture.base.join("old-user-state");
    move_database(&roots.global_config_db(), &holding.join("config.db"));
    move_database(&roots.auth_db(), &holding.join("auth.db"));
    move_tree_entry(&roots.global_extensions_dir(), &holding.join("extensions"));
    move_tree_entry(
        &roots.official_extensions_state_file(),
        &holding.join(".official-extensions-seeded"),
    );
    fs::create_dir_all(holding.join("skills/old-skill")).unwrap();
    fs::write(
        holding.join("skills/old-skill/SKILL.md"),
        "---\nname: old-skill\ndescription: Kept skill\n---\n\nBODY\n",
    )
    .unwrap();
    for directory in [roots.data_dir(), roots.state_dir(), roots.cache_dir()] {
        let _ = fs::remove_dir_all(directory);
    }
    move_tree_entry(&holding, &old_user_root(fixture));
    let wal = old_user_root(fixture).join("config.db-wal");
    assert!(
        fs::metadata(&wal).is_ok_and(|metadata| metadata.len() > 0),
        "the old settings must still be in the write-ahead log"
    );
}

fn start_mock() -> MockLlmServer {
    MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "still configured".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    )
}

fn assert_old_setup_still_works(fixture: &TestFixture, server: &MockLlmServer) {
    let listed = fixture.run_lh(&["list"]);
    let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
    assert!(
        listed.contains("custom-tool") && listed.contains("custom-provider"),
        "custom extensions are missing:\n{listed}"
    );
    let output = fixture.run_exec(&["--json", "use the old login and model"]);
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["final_text"], "still configured");
    let requests = server.recorded_json_requests();
    assert!(
        request_tool_names(&requests[0]).contains(&"custom_echo".to_owned()),
        "the custom tool is not offered: {requests:?}"
    );
    let roots = fixture.roots();
    assert!(
        roots
            .global_skills_dir()
            .join("old-skill/SKILL.md")
            .is_file()
    );
    assert!(!old_user_root(fixture).join("config.db").exists());
}

#[test]
fn official_install_after_an_upgrade_keeps_login_settings_and_custom_extensions() {
    let fixture = TestFixture::new("upgrade-official-install");
    let server = start_mock();
    seed_0_6_user_state(&fixture, &server.base_url());

    let installed = fixture.run_lh(&["install", "official"]);
    assert!(
        installed.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&installed.stderr)
    );
    assert_old_setup_still_works(&fixture, &server);
}

#[test]
fn global_extension_command_after_an_upgrade_keeps_old_settings() {
    let fixture = TestFixture::new("upgrade-ext-command");
    let server = start_mock();
    seed_0_6_user_state(&fixture, &server.base_url());

    let added = fixture.run_lh(&["ext", "mcp", "add", "notes", "--", "notes-server"]);
    assert!(
        added.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&added.stderr)
    );
    assert_old_setup_still_works(&fixture, &server);
}

#[test]
fn half_finished_upgrade_moves_what_is_missing_and_replaces_nothing() {
    let fixture = TestFixture::new("upgrade-half-finished");
    let server = start_mock();
    seed_0_6_user_state(&fixture, &server.base_url());
    let old_extensions = old_user_root(&fixture).join("extensions");
    let current_extensions = fixture.roots().global_extensions_dir();
    let old_copy = old_extensions.join("custom-tool");
    let current_copy = current_extensions.join("custom-tool");
    fs::create_dir_all(&current_copy).unwrap();
    for file in ["extension.toml", "main.lua"] {
        fs::copy(old_copy.join(file), current_copy.join(file)).unwrap();
    }
    fs::write(old_copy.join("note.txt"), "old copy").unwrap();
    fs::write(current_copy.join("note.txt"), "current copy").unwrap();

    assert_old_setup_still_works(&fixture, &server);
    assert_eq!(
        fs::read_to_string(current_copy.join("note.txt")).unwrap(),
        "current copy"
    );
    assert_eq!(
        fs::read_to_string(
            old_user_root(&fixture).join("extensions.replaced/custom-tool/note.txt")
        )
        .unwrap(),
        "old copy"
    );

    let removed = fixture.run_lh(&["remove", "custom-tool"]);
    assert!(removed.status.success());
    let listed = fixture.run_lh(&["list"]);
    assert!(
        !String::from_utf8_lossy(&listed.stdout).contains("custom-tool"),
        "a removed extension came back from the old directory"
    );
}

#[cfg(unix)]
#[test]
fn failed_settings_move_is_reported_and_retried_without_starting_fresh() {
    use lh_e2e::fixtures::{query_count, query_strings};
    use std::os::unix::fs::PermissionsExt as _;

    let fixture = TestFixture::new("upgrade-retry");
    let server = start_mock();
    seed_0_6_user_state(&fixture, &server.base_url());
    let global = fixture.roots().global_dir();
    fs::create_dir_all(&global).unwrap();
    fs::set_permissions(&global, fs::Permissions::from_mode(0o555)).unwrap();
    let refused = fixture.run_lh(&["list"]);
    fs::set_permissions(&global, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!refused.status.success());
    let message = String::from_utf8_lossy(&refused.stderr).into_owned();
    assert!(
        message.contains("could not move") && message.contains("config.db"),
        "stderr={message}"
    );
    assert!(!fixture.global_config_db().exists());
    assert!(old_user_root(&fixture).join("config.db").is_file());

    assert_old_setup_still_works(&fixture, &server);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    assert_eq!(
        runtime.block_on(query_strings(
            &fixture.global_config_db(),
            "SELECT value FROM configuration WHERE key = 'model'"
        )),
        vec!["mock/m1".to_owned()]
    );
    assert_eq!(
        runtime.block_on(query_count(
            &fixture.auth_db(),
            "SELECT COUNT(*) FROM credential"
        )),
        1
    );
}
