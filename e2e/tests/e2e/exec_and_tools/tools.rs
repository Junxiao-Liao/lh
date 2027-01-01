use std::fs;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use serde_json::{Value, json};

use super::{
    assert_rejected_without_effect, exact_edit, recorded_tool_result, run_single_tool,
    run_tool_calls,
};

#[test]
fn read_tool_reports_missing_directory_and_empty_offset_precisely() {
    let missing_fixture = TestFixture::new("read-missing");
    let missing = run_single_tool(&missing_fixture, "read", json!({ "path": "missing.txt" }));
    let output = tool_output(&missing.server, "contract_call");
    assert!(
        output.contains("missing.txt does not exist") && !output.contains("not a regular file")
    );

    let directory_fixture = TestFixture::new("read-directory");
    fs::create_dir_all(directory_fixture.root.join("nested")).unwrap();
    let directory = run_single_tool(&directory_fixture, "read", json!({ "path": "nested" }));
    let output = tool_output(&directory.server, "contract_call");
    assert!(output.contains("nested is a directory, not a file") && output.contains("use bash"));

    let empty_fixture = TestFixture::new("read-empty");
    fs::write(empty_fixture.root.join("empty.txt"), "").unwrap();
    let empty = run_single_tool(
        &empty_fixture,
        "read",
        json!({ "path": "empty.txt", "offset": 2 }),
    );
    assert!(
        tool_output(&empty.server, "contract_call")
            .contains("empty.txt is empty (0 lines); requested offset 2 is past EOF")
    );
}

#[cfg(unix)]
#[test]
fn read_tool_reports_broken_symlink_target_precisely() {
    let fixture = TestFixture::new("read-broken-symlink");
    std::os::unix::fs::symlink("absent-target.txt", fixture.root.join("broken-link.txt")).unwrap();
    let run = run_single_tool(&fixture, "read", json!({ "path": "broken-link.txt" }));
    let output = tool_output(&run.server, "contract_call");
    assert!(
        output.contains("broken-link.txt is a broken symlink")
            && output.contains("absent-target.txt")
    );
}

#[test]
fn bash_rejects_unknown_keys_before_executing() {
    let fixture = TestFixture::new("bash-unknown-key");
    let run = run_single_tool(
        &fixture,
        "bash",
        json!({ "command": lh_e2e::shell_create_file_command("cwd-marker.txt"), "cwd": "nested" }),
    );
    let output = tool_output(&run.server, "contract_call");
    assert!(
        output.contains("unknown argument(s) for bash: cwd")
            && output.contains("cd inside command")
    );
    assert!(!fixture.root.join("cwd-marker.txt").exists());
    assert_rejected_without_effect(&fixture, &run, "contract_call");
}

#[test]
fn edit_and_write_report_directory_targets_without_raw_os_errors() {
    let edit_fixture = TestFixture::new("edit-directory");
    fs::create_dir_all(edit_fixture.root.join("nested")).unwrap();
    let edit = run_single_tool(
        &edit_fixture,
        "edit",
        exact_edit("nested", "anything", "replacement"),
    );
    let output = tool_output(&edit.server, "contract_call");
    assert!(
        output.contains("nested is a directory, not a file") && !output.contains("os error 21")
    );

    let write_fixture = TestFixture::new("write-directory");
    fs::create_dir_all(write_fixture.root.join("nested")).unwrap();
    let write = run_single_tool(
        &write_fixture,
        "write",
        json!({ "path": "nested", "content": "replacement\n" }),
    );
    let output = tool_output(&write.server, "contract_call");
    assert!(
        output.contains("nested is a directory, not a file") && !output.contains("os error 21")
    );
}

#[test]
fn edit_rejects_empty_old_text_with_write_guidance() {
    let fixture = TestFixture::new("edit-empty-old");
    fs::write(fixture.root.join("note.txt"), "alpha\n").unwrap();
    let run = run_single_tool(&fixture, "edit", exact_edit("note.txt", "", "beta"));
    let output = tool_output(&run.server, "contract_call");
    assert!(
        output.contains("old_text must be a non-empty string")
            && output.contains("use write to create or overwrite a file")
    );
    assert_rejected_without_effect(&fixture, &run, "contract_call");
}

#[test]
fn edit_reports_file_deleted_before_edit_as_missing_without_malformed_revisions() {
    let fixture = TestFixture::new("edit-deleted");
    fs::write(fixture.root.join("stale.txt"), "alpha\n").unwrap();
    let run = run_tool_calls(
        &fixture,
        vec![
            ("read_stale", "read", json!({ "path": "stale.txt" })),
            (
                "delete_stale",
                "bash",
                json!({ "command": lh_e2e::shell_remove_file_command("stale.txt") }),
            ),
            (
                "edit_stale",
                "edit",
                exact_edit("stale.txt", "alpha\n", "beta\n"),
            ),
        ],
    );
    let output = tool_output(&run.server, "edit_stale");
    assert!(output.contains("stale.txt does not exist; use write to create it"));
    assert!(!output.contains("is now )") && !output.contains("os error"));
}

#[test]
fn edit_mismatch_returns_context_near_the_closest_anchor() {
    let fixture = TestFixture::new("edit-anchor");
    let mut lines: Vec<String> = (1..=80).map(|line| format!("filler line {line}")).collect();
    lines[59] = "line 60 anchor alpha unique".to_owned();
    fs::write(fixture.root.join("large.txt"), lines.join("\n") + "\n").unwrap();
    let run = run_single_tool(
        &fixture,
        "edit",
        exact_edit(
            "large.txt",
            "line 60 anchor alpha unique\nwrong line",
            "replacement",
        ),
    );
    let output = tool_output(&run.server, "contract_call");
    assert!(output.contains("line 60 anchor alpha unique") && output.contains("of 80"));
    assert!(!output.contains("Lines 1-40"));
}

#[test]
fn exec_edit_reports_stale_deleted_revision() {
    let fixture = TestFixture::new("edit-stale-deleted");
    fixture.suppress_official_extensions();
    fs::write(fixture.root.join("victim.txt"), "first\nsecond\n").unwrap();
    fixture.configure_key("edit.mode", "patch");
    let diff = "--- a/victim.txt\n+++ /dev/null\n--- a/victim.txt\n+++ b/victim.txt\n@@ -1,2 +1,2 @@\n-first\n-second\n+firstx\n+secondx\n";
    let run = run_single_tool(&fixture, "edit", json!({ "diff": diff }));
    let output = tool_output(&run.server, "contract_call");
    assert!(output.contains("victim.txt was deleted since it was last read (expected revision"));
    assert!(
        output.contains("use write if you intend to recreate it") && !output.contains("is now )")
    );
}

#[test]
fn extension_validation_and_malformed_json_have_no_effect_outcome() {
    let fixture = TestFixture::new("ext-validation-effect");
    let source = fixture.write_extension(
        "validation-ext",
        "name = \"validation-ext\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n",
        "register_tool(\"validation_echo\", \"Validation echo\", { type = \"object\" }, function(args) if not args.url or args.url == \"\" then error(\"url must be a non-empty string\") end return \"ok\" end)\n",
    );
    fixture.install_extension(&source, None);
    let run = run_single_tool(&fixture, "validation_echo", json!({ "url": "" }));
    assert!(tool_output(&run.server, "contract_call").contains("url must be a non-empty string"));
    assert_eq!(
        recorded_tool_result(&fixture, &run.output, "contract_call")["effect_outcome"],
        "none"
    );

    let frame = json!({
        "choices": [{
            "delta": { "tool_calls": [{ "index": 0, "id": "contract_call", "function": { "name": "validation_echo", "arguments": "{\"url\":\"https://example.com\"" } }] },
            "finish_reason": "tool_calls"
        }],
        "usage": { "prompt_tokens": 10, "completion_tokens": 4 }
    });
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Raw {
                content_type: "text/event-stream",
                payload: format!("data: {frame}\n\ndata: [DONE]\n\n"),
            },
            MockTurnReply::Text {
                text: "tool contract complete".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let output = fixture.run_exec(&["--json", "--allow-mutations", "run malformed"]);
    assert!(
        tool_output(&server, "contract_call").contains("arguments are missing or malformed JSON")
    );
    let result = recorded_tool_result(&fixture, &output, "contract_call");
    assert_eq!(result["execution_outcome"], "rejected", "{result}");
    assert_eq!(result["effect_outcome"], "none", "{result}");
}

fn assert_no_number_types(schema: &Value, path: &str) {
    if schema.get("type").and_then(Value::as_str) == Some("number") {
        panic!("{path} uses number instead of integer: {schema}");
    }
    for key in ["properties", "items", "anyOf", "oneOf", "allOf", "$defs"] {
        match &schema[key] {
            Value::Object(entries) => {
                for (name, child) in entries {
                    assert_no_number_types(child, &format!("{path}.{key}.{name}"));
                }
            }
            Value::Array(children) => {
                for (index, child) in children.iter().enumerate() {
                    assert_no_number_types(child, &format!("{path}.{key}[{index}]"));
                }
            }
            _ => {}
        }
    }
}

#[test]
fn advertised_tool_schemas_use_integer_types_strict_keys_and_descriptions() {
    let fixture = TestFixture::new("schema-contract");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "schema complete".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.run_exec(&["--json", "inspect schemas"]);
    let request = server.recorded_json_requests().into_iter().next().unwrap();
    let tools = request["tools"].as_array().unwrap();
    let builtins = [
        "ask",
        "bash",
        "dynamic_workflow",
        "edit",
        "plan",
        "read",
        "skill",
        "subagent",
        "write",
    ];
    for tool in tools {
        let function = &tool["function"];
        let name = function["name"].as_str().unwrap_or("<unnamed>");
        assert!(
            function["description"]
                .as_str()
                .is_some_and(|d| !d.trim().is_empty())
        );
        if builtins.contains(&name) {
            assert_eq!(
                function["parameters"]["additionalProperties"], false,
                "tool {name}"
            );
        }
        assert_no_number_types(&function["parameters"], name);
        if let Some(properties) = function["parameters"]["properties"].as_object() {
            for (key, property) in properties {
                assert!(
                    property["description"]
                        .as_str()
                        .is_some_and(|d| !d.trim().is_empty()),
                    "{name}.{key}"
                );
            }
        }
    }
}

#[test]
fn an_array_sent_as_text_is_read_or_named_as_the_problem() {
    let fixture = TestFixture::new("array-as-text");
    fs::write(fixture.root.join("note.txt"), "alpha\n").unwrap();
    let mut whole_call_as_text = exact_edit("note.txt", "alpha", "beta");
    whole_call_as_text["files"] = json!(whole_call_as_text["files"].to_string());
    let mut edits_as_text = exact_edit("note.txt", "beta", "gamma");
    edits_as_text["files"][0]["edits"] = json!(edits_as_text["files"][0]["edits"].to_string());
    let broken =
        json!({ "files": "[{\"path\": \"note.txt\", \"edits\": [{\"old_text\": \"a\nb\"" });
    let run = run_tool_calls(
        &fixture,
        vec![
            ("read_first", "read", json!({ "path": "note.txt" })),
            ("files", "edit", whole_call_as_text),
            ("edits", "edit", edits_as_text),
            ("broken", "edit", broken),
            ("plan", "plan", json!({ "entries": "one, two" })),
        ],
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("note.txt")).unwrap(),
        "gamma\n",
        "{} {}",
        tool_output(&run.server, "files"),
        tool_output(&run.server, "edits")
    );
    for (call_id, message) in [
        ("broken", "files is a string; send a JSON array"),
        ("plan", "entries is a string; send a JSON array"),
    ] {
        let answer = tool_output(&run.server, call_id);
        assert!(answer.contains(message), "{answer}");
        assert_rejected_without_effect(&fixture, &run, call_id);
    }
}
