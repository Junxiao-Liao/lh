#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    process::{Command, Output, Stdio},
};

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

fn binary() -> &'static str {
    lh_e2e::lh_bin()
}

fn run_exec(fixture: &TestFixture, args: &[&str]) -> Output {
    let output = Command::new(binary())
        .arg("exec")
        .args(args)
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

struct ToolRun {
    server: MockLlmServer,
    output: Output,
}

fn run_tool_calls(fixture: &TestFixture, calls: Vec<(&str, &str, Value)>) -> ToolRun {
    let mut turns = calls
        .into_iter()
        .map(|(call_id, name, args)| MockTurnReply::ToolCall {
            call_id: call_id.to_owned(),
            name: name.to_owned(),
            args,
        })
        .collect::<Vec<_>>();
    turns.push(MockTurnReply::Text {
        text: "tool contract complete".to_owned(),
        delay_ms: 0,
    });
    let server = MockLlmServer::start(turns, "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let output = run_exec(
        fixture,
        &[
            "--json",
            "--allow-mutations",
            "exercise the requested tools",
        ],
    );
    ToolRun { server, output }
}

fn run_single_tool(fixture: &TestFixture, name: &str, args: Value) -> ToolRun {
    run_tool_calls(fixture, vec![("contract_call", name, args)])
}

fn tool_output(server: &MockLlmServer, call_id: &str) -> String {
    server
        .recorded_json_requests()
        .iter()
        .flat_map(|request| {
            request["messages"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|message| message["role"] == "tool")
                .filter(|message| message["tool_call_id"] == call_id)
                .filter_map(|message| message["content"].as_str().map(str::to_owned))
                .collect::<Vec<_>>()
        })
        .next_back()
        .unwrap_or_else(|| {
            panic!(
                "missing tool output for {call_id}: {:?}",
                server.recorded_requests()
            )
        })
}

fn session_id(output: &Output) -> String {
    serde_json::from_slice::<Value>(&output.stdout).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn debug_tool_event(fixture: &TestFixture, output: &Output, call_id: &str) -> Value {
    let path = fixture
        .root
        .join(".agents/sessions")
        .join(session_id(output))
        .join("debug.jsonl");
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
    text.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .rev()
        .find(|event| event["kind"] == "tool_completed" && event["call_id"] == call_id)
        .unwrap_or_else(|| panic!("missing debug completion for {call_id}: {text}"))
}

fn exact_edit(path: &str, old_text: &str, new_text: &str) -> Value {
    json!({
        "files": [{
            "path": path,
            "edits": [{ "old_text": old_text, "new_text": new_text }]
        }]
    })
}

fn assert_rejected_without_effect(fixture: &TestFixture, run: &ToolRun, call_id: &str) {
    let event = debug_tool_event(fixture, &run.output, call_id);
    assert_eq!(event["outcome"], "rejected", "debug event: {event}");
    assert_eq!(event["effect_outcome"], "none", "debug event: {event}");
}

#[test]
fn read_tool_reports_missing_directory_and_empty_offset_precisely() {
    let missing_fixture = TestFixture::new("read-missing");
    let missing = run_single_tool(&missing_fixture, "read", json!({ "path": "missing.txt" }));
    let output = tool_output(&missing.server, "contract_call");
    assert!(
        output.contains("missing.txt does not exist"),
        "missing-file output: {output}"
    );
    assert!(
        !output.contains("not a regular file"),
        "missing-file output must not use the old opaque wording: {output}"
    );

    let directory_fixture = TestFixture::new("read-directory");
    fs::create_dir_all(directory_fixture.root.join("nested")).unwrap();
    let directory = run_single_tool(&directory_fixture, "read", json!({ "path": "nested" }));
    let output = tool_output(&directory.server, "contract_call");
    assert!(
        output.contains("nested is a directory, not a file"),
        "directory output: {output}"
    );
    assert!(
        output.contains("use bash") && output.contains("inspect directories"),
        "directory output should name the directory inspection path: {output}"
    );

    let empty_fixture = TestFixture::new("read-empty");
    fs::write(empty_fixture.root.join("empty.txt"), "").unwrap();
    let empty = run_single_tool(
        &empty_fixture,
        "read",
        json!({ "path": "empty.txt", "offset": 2 }),
    );
    let output = tool_output(&empty.server, "contract_call");
    assert!(
        output.contains("empty.txt is empty (0 lines); requested offset 2 is past EOF"),
        "empty-file output: {output}"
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
            && output.contains("does not exist"),
        "broken symlink output: {output}"
    );
}

#[test]
fn bash_rejects_unknown_keys_before_executing() {
    let fixture = TestFixture::new("bash-unknown-key");
    let run = run_single_tool(
        &fixture,
        "bash",
        json!({
            "command": lh_e2e::shell_create_file_command("cwd-marker.txt"),
            "cwd": "nested"
        }),
    );
    let output = tool_output(&run.server, "contract_call");
    assert!(
        output.contains("unknown argument(s) for bash: cwd"),
        "unknown-key output: {output}"
    );
    assert!(
        output.contains("valid arguments") && output.contains("cd inside command"),
        "unknown-key output should explain valid keys and subdirectory execution: {output}"
    );
    assert!(
        !fixture.root.join("cwd-marker.txt").exists(),
        "a rejected bash call must not execute in the workspace root"
    );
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
        output.contains("nested is a directory, not a file"),
        "edit directory output: {output}"
    );
    assert!(
        !output.contains("os error 21") && !output.contains("Is a directory"),
        "edit directory output must not expose the raw OS error: {output}"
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
        output.contains("nested is a directory, not a file"),
        "write directory output: {output}"
    );
    assert!(
        !output.contains("os error 21") && !output.contains("Is a directory"),
        "write directory output must not expose the raw OS error: {output}"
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
            && output.contains("use write to create or overwrite a file"),
        "empty old_text output: {output}"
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
    assert!(
        output.contains("stale.txt does not exist; use write to create it"),
        "deleted-before-edit output accurately reports the missing file: {output}"
    );
    assert!(
        !output.contains("is now )") && !output.contains("<expected>"),
        "deleted-file output must not expose malformed revision text: {output}"
    );
    assert!(
        !output.contains("os error"),
        "deleted-file output must not leak raw OS errors: {output}"
    );
}

#[test]
fn edit_mismatch_returns_context_near_the_closest_anchor() {
    let fixture = TestFixture::new("edit-anchor");
    let mut lines = (1..=80)
        .map(|line| format!("filler line {line}"))
        .collect::<Vec<_>>();
    lines[59] = "line 60 anchor alpha unique".to_owned();
    fs::write(fixture.root.join("large.txt"), lines.join("\n") + "\n").unwrap();
    let run = run_single_tool(
        &fixture,
        "edit",
        exact_edit(
            "large.txt",
            "line 60 anchor alpha unique\nintentionally wrong following line",
            "replacement",
        ),
    );
    let output = tool_output(&run.server, "contract_call");
    assert!(
        output.contains("line 60 anchor alpha unique"),
        "mismatch output should include the closest matching anchor: {output}"
    );
    assert!(
        output.contains("Lines") && output.contains("of 80"),
        "mismatch output should label exact line ranges: {output}"
    );
    assert!(
        !output.contains("Lines 1-40") && !output.contains("filler line 1\nfiller line 2"),
        "mismatch output must not default to the unrelated first forty lines: {output}"
    );
}

#[test]
fn orchestration_tools_reject_unknown_keys_as_rejected_without_effects() {
    let cases = [
        (
            "subagent",
            json!({
                "agent": "explore",
                "task": "inspect the workspace",
                "unexpected": true
            }),
        ),
        (
            "deep_research",
            json!({
                "action": "run",
                "question": "what changed?",
                "unexpected": true
            }),
        ),
        (
            "dynamic_workflow",
            json!({
                "script": "return {}",
                "unexpected": true
            }),
        ),
    ];
    for (tool, arguments) in cases {
        let fixture = TestFixture::new(&format!("{tool}-unknown-key"));
        let run = run_single_tool(&fixture, tool, arguments);
        let output = tool_output(&run.server, "contract_call");
        assert!(
            output.contains(&format!("unknown argument(s) for {tool}: unexpected")),
            "{tool} unknown-key output: {output}"
        );
        assert!(
            output.contains("valid arguments"),
            "{tool} unknown-key output should list valid arguments: {output}"
        );
        assert_rejected_without_effect(&fixture, &run, "contract_call");
    }
}

#[test]
fn extension_validation_failure_has_no_effect_outcome() {
    let fixture = TestFixture::new("extension-validation-effect");
    let source = fixture.write_extension(
        "validation-ext",
        "name = \"validation-ext\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n",
        r#"register_tool("validation_echo", "Validation echo", { type = "object" }, function(args)
    if not args.url or args.url == "" then
        error("url must be a non-empty string")
    end
    return "ok"
end)
"#,
    );
    fixture.install_extension(&source, None);
    let run = run_single_tool(&fixture, "validation_echo", json!({ "url": "" }));
    let output = tool_output(&run.server, "contract_call");
    assert!(
        output.contains("url must be a non-empty string"),
        "extension validation output: {output}"
    );
    let event = debug_tool_event(&fixture, &run.output, "contract_call");
    assert_eq!(event["effect_outcome"], "none", "debug event: {event}");
}

#[test]
fn extension_malformed_json_is_rejected_without_effect() {
    let fixture = TestFixture::new("extension-malformed-json");
    let source = fixture.write_extension(
        "validation-ext",
        "name = \"validation-ext\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n",
        r#"register_tool("validation_echo", "Validation echo", { type = "object" }, function(args)
    return "ok"
end)
"#,
    );
    fixture.install_extension(&source, None);
    let malformed = "{\"url\":\"https://example.com\"";
    let frame = json!({
        "choices": [{
            "delta": {
                "tool_calls": [{
                    "index": 0,
                    "id": "contract_call",
                    "function": { "name": "validation_echo", "arguments": malformed }
                }]
            },
            "finish_reason": "tool_calls"
        }],
        "usage": { "prompt_tokens": 10, "completion_tokens": 4 }
    });
    let first_sse = format!("data: {frame}\n\ndata: [DONE]\n\n");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Raw {
                content_type: "text/event-stream",
                payload: first_sse,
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
    let output = run_exec(
        &fixture,
        &[
            "--json",
            "--allow-mutations",
            "run the malformed extension call",
        ],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let tool_result = tool_output(&server, "contract_call");
    assert!(
        tool_result.contains("arguments are missing or malformed JSON"),
        "malformed extension output: {tool_result}"
    );
    assert!(
        tool_result.contains("rejected"),
        "malformed extension output should be rejected: {tool_result}"
    );
    let event = debug_tool_event(&fixture, &output, "contract_call");
    assert_eq!(event["outcome"], "rejected", "debug event: {event}");
    assert_eq!(event["effect_outcome"], "none", "debug event: {event}");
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
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "schema complete".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    run_exec(&fixture, &["--json", "inspect schemas"]);
    let request = server
        .recorded_json_requests()
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("missing schema request"));
    let tools = request["tools"].as_array().unwrap();
    let schema = |name: &str| {
        tools
            .iter()
            .find(|tool| tool["function"]["name"] == name)
            .unwrap_or_else(|| panic!("missing {name} schema: {tools:?}"))["function"]
            .clone()
    };
    let builtin_tools = [
        "ask",
        "bash",
        "deep_research",
        "dynamic_workflow",
        "edit",
        "memory",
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
                .is_some_and(|description| !description.trim().is_empty()),
            "tool {name} lacks a description"
        );
        if builtin_tools.contains(&name) {
            assert_eq!(
                function["parameters"]["additionalProperties"], false,
                "builtin tool {name} does not advertise strict argument keys: {function}"
            );
        }
        assert_no_number_types(&function["parameters"], name);
        if let Some(properties) = function["parameters"]["properties"].as_object() {
            for (key, property) in properties {
                assert!(
                    property["description"]
                        .as_str()
                        .is_some_and(|description| !description.trim().is_empty()),
                    "tool {name}.{key} lacks a schema description: {property}"
                );
            }
        }
    }

    let read = schema("read");
    let read_properties = &read["parameters"]["properties"];
    assert_eq!(read_properties["offset"]["type"], "integer");
    assert_eq!(read_properties["limit"]["type"], "integer");
    for key in ["path", "offset", "limit"] {
        assert!(
            read_properties[key]["description"]
                .as_str()
                .is_some_and(|description| !description.is_empty()),
            "read.{key} lacks a schema description: {read_properties}"
        );
    }
    let bash = schema("bash");
    assert_eq!(bash["parameters"]["additionalProperties"], false);
    let bash_properties = &bash["parameters"]["properties"];
    assert_eq!(bash_properties["timeout"]["type"], "integer");
    assert_eq!(bash_properties["cursor"]["type"], "integer");
    assert!(
        bash["description"]
            .as_str()
            .is_some_and(|description| description.contains("workspace root")),
        "bash description should state the working directory contract: {bash}"
    );
    let write = schema("write");
    for key in ["path", "content"] {
        assert!(
            write["parameters"]["properties"][key]["description"]
                .as_str()
                .is_some_and(|description| !description.is_empty()),
            "write.{key} lacks a schema description: {write}"
        );
    }
}
