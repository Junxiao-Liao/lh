use std::{collections::BTreeMap, fs, path::Path};

use lh_e2e::fixtures::{TestFixture, query_count};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, request_tool_names};
use serde_json::json;

fn snapshot_tree(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            snapshot_tree(root, &path, out);
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            out.insert(rel, fs::read(&path).unwrap());
        }
    }
}

#[test]
fn read_only_legacy_agents_skills_and_extensions_are_discovered_without_writing() {
    let fixture = TestFixture::new("ro-agents-compat");
    fixture.suppress_official_extensions();
    let skill_dir = fixture.root.join(".agents/skills/legacy-ro-skill");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: legacy-ro-skill\ndescription: Read-only legacy skill\n---\n\nLEGACY_RO_SKILL_BODY\n",
    )
    .unwrap();
    let ext_dir = fixture.root.join(".agents/extensions/legacy-ro-ext");
    fs::create_dir_all(&ext_dir).unwrap();
    fs::write(
        ext_dir.join("extension.toml"),
        "name = \"legacy-ro-ext\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n",
    )
    .unwrap();
    fs::write(
        ext_dir.join("main.lua"),
        "register_tool(\"ro_legacy_tool\", \"Legacy tool\", { type = \"object\" }, function() return \"should-not-run-untrusted\" end)\n",
    )
    .unwrap();

    let agents_root = fixture.root.join(".agents");
    let mut before = BTreeMap::new();
    snapshot_tree(&agents_root, &agents_root, &mut before);

    let list = fixture.run_lh(&["list"]);
    assert!(list.status.success());
    let listed = String::from_utf8_lossy(&list.stdout);
    assert!(
        listed.contains("legacy-ro-ext") && listed.contains("[untrusted]"),
        "list:\n{listed}"
    );

    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "load-ro-skill".to_owned(),
                name: "skill".to_owned(),
                args: json!({ "name": "legacy-ro-skill" }),
            },
            MockTurnReply::Text {
                text: "ro compat complete".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.run_exec(&["--json", "load legacy skill"]);

    let requests = server.captured_json_requests();
    assert!(
        !request_tool_names(&requests[0])
            .iter()
            .any(|name| name == "ro_legacy_tool")
    );
    assert!(
        server
            .recorded_requests()
            .join("\n")
            .contains("LEGACY_RO_SKILL_BODY")
    );

    let mut after = BTreeMap::new();
    snapshot_tree(&agents_root, &agents_root, &mut after);
    assert_eq!(
        after, before,
        ".agents/ tree was modified during discovery/execution"
    );
    assert!(fixture.project_config_db().is_file());
    let rt = tokio::runtime::Runtime::new().unwrap();
    assert_eq!(
        rt.block_on(query_count(
            &fixture.project_config_db(),
            "SELECT COUNT(*) FROM extension_trust"
        )),
        0
    );
}
