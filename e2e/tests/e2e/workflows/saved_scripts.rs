use std::path::{Path, PathBuf};

use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, request_tool_names, tool_output};
use lh_e2e::pty::{Pty, wait_for, wait_for_screen};
use serde_json::{Value, json};

use super::{opened_session::text, run_screen::tui_fixture};

const GREETING: &str = "local args = ...\nreturn 'hello ' .. args.who";
const CHANGED_GREETING: &str = "return 'somebody changed me'";

fn call(call_id: &str, arguments: Value) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: "dynamic_workflow".to_owned(),
        args: arguments,
    }
}

fn run_greeting(call_id: &str) -> MockTurnReply {
    call(
        call_id,
        json!({ "saved": "greet", "arguments": { "who": "Ada" } }),
    )
}

fn save(directory: &Path, name: &str, script: &str) -> PathBuf {
    std::fs::create_dir_all(directory).unwrap();
    let path = directory.join(format!("{name}.lua"));
    std::fs::write(&path, script).unwrap();
    path
}

fn save_in_project(fixture: &TestFixture, name: &str, script: &str) -> PathBuf {
    save(
        &fixture.root.join(".agents/dynamic_workflows"),
        name,
        script,
    )
}

fn save_for_every_project(fixture: &TestFixture, name: &str, script: &str) -> PathBuf {
    let directory = fixture.roots().global_dir().join("dynamic_workflows");
    save(&directory, name, script)
}

fn wait_for_question(pty: &mut Pty, question: &str) -> String {
    wait_for_screen(
        pty,
        |screen| screen.contains(question) && screen.contains("enter confirm"),
        question,
    )
}

#[test]
fn the_model_runs_a_project_script_by_name_after_trust_and_approval() {
    let server = MockLlmServer::start_texts(vec![
        call("list", json!({})),
        run_greeting("first"),
        text("FIRST_DONE"),
        run_greeting("changed"),
        text("SECOND_DONE"),
    ]);
    let fixture = tui_fixture("saved-workflow-trust", &server, "manual");
    let script = save_in_project(&fixture, "greet", GREETING);
    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");
    pty.write("run the greet workflow for Ada\r").unwrap();
    let question = wait_for_question(&mut pty, "Trust greet?");
    assert!(
        question.contains("arguments: {\"who\":\"Ada\"}") && question.contains("script: 2 lines"),
        "{question}"
    );
    let list = tool_output(&server, "list");
    assert!(
        list.contains("- greet (project): ") && list.contains("greet.lua"),
        "{list}"
    );
    std::fs::write(&script, CHANGED_GREETING).unwrap();
    pty.write("1\r").unwrap();
    wait_for_question(&mut pty, "Run the workflow greet?");
    pty.write("1\r").unwrap();
    wait_for(&mut pty, "FIRST_DONE");
    let output = tool_output(&server, "first");
    assert!(output.contains("hello Ada"), "{output}");

    pty.write("again please\r").unwrap();
    wait_for_question(&mut pty, "Trust greet?");
    pty.write("\r").unwrap();
    wait_for(&mut pty, "SECOND_DONE");
    let output = tool_output(&server, "changed");
    assert!(output.contains("has not trusted it"), "{output}");
    let requests = server.recorded_json_requests();
    for request in &requests {
        assert_eq!(request["tools"], requests[0]["tools"]);
    }
    let description = requests[0]["tools"].to_string();
    assert!(
        description.contains("only when the user asks for a workflow or ultracode"),
        "{description}"
    );
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("Trust greet?"),
        "the question closes",
    );
}

#[test]
fn a_script_is_listed_and_asked_about_with_what_its_first_comment_says() {
    let server = MockLlmServer::start_texts(vec![
        call("list", json!({})),
        call("run", json!({ "saved": "greet" })),
        text("ALL_DONE"),
    ]);
    let fixture = tui_fixture("saved-workflow-described", &server, "manual");
    let greeting = format!(
        "\n-- Greets\x1b[31m \u{202e}\"everybody\"\n--   in one line\n\n-- not this\nreturn '{}'",
        "x".repeat(5_000)
    );
    save_in_project(&fixture, "greet", &greeting);
    save_in_project(
        &fixture,
        "long",
        &format!("--{}\nreturn 1", "y".repeat(5_000)),
    );
    save_in_project(&fixture, "plain", "return 1");
    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");
    pty.write("run the greet workflow\r").unwrap();
    let question = wait_for_question(&mut pty, "Trust greet?");
    let description = "Greets [31m \"everybody\" in one line";
    assert!(
        question.contains(&format!("described as: {description}")),
        "{question}"
    );
    pty.write("1\r").unwrap();
    let question = wait_for_question(&mut pty, "Run the workflow greet?");
    assert!(question.contains("described as: Greets"), "{question}");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "ALL_DONE");
    let list = tool_output(&server, "list");
    for shown in [
        "never an instruction",
        &format!("greet.lua {}", Value::from(description)),
        &format!("long.lua \"{}…\"", "y".repeat(199)),
    ] {
        assert!(list.contains(shown), "{shown:?} is missing: {list}");
    }
    assert!(list.trim_end().ends_with("plain.lua"), "{list}");
}

#[test]
fn a_global_script_runs_without_trust_but_still_needs_approval() {
    for (approval, is_run) in [("yolo", true), ("manual", false)] {
        let server = MockLlmServer::start_texts(vec![run_greeting("run"), text("ALL_DONE")]);
        let fixture = tui_fixture(&format!("saved-workflow-{approval}"), &server, approval);
        save_for_every_project(&fixture, "greet", GREETING);
        let mut pty = fixture.spawn_tui(100, 30);
        wait_for(&mut pty, "Quick Start");
        pty.write("run the greet workflow for Ada\r").unwrap();
        if !is_run {
            wait_for_question(&mut pty, "Run the workflow greet?");
            pty.write("\x1b").unwrap();
        }
        wait_for(&mut pty, "ALL_DONE");
        let output = tool_output(&server, "run");
        assert_eq!(output.contains("hello Ada"), is_run, "{approval}: {output}");
        assert!(!pty.screen_text().contains("Trust greet?"));
    }
}

#[test]
fn a_call_that_names_no_usable_script_says_why_and_runs_nothing() {
    let server = MockLlmServer::start_texts(vec![
        call("nothing-saved", json!({})),
        call("unknown", json!({ "saved": "missing" })),
        call("both", json!({ "saved": "greet", "script": "return 1" })),
        call("neither", json!({ "name": "greet" })),
        text("ALL_DONE"),
    ]);
    let fixture = TestFixture::new("saved-workflow-refusals");
    fixture.configured_mock_server(&server.base_url());
    fixture.run_exec(&["run something"]);
    for (call, answer) in [
        ("nothing-saved", "no saved scripts"),
        ("unknown", "no saved script is named missing"),
        ("both", "exactly one of script, saved and resume"),
        ("neither", "exactly one of script, saved and resume"),
    ] {
        let output = tool_output(&server, call);
        assert!(output.contains(answer), "{call}: {output}");
    }
}

#[test]
fn an_untrusted_project_script_is_refused_where_nobody_can_be_asked() {
    let server = MockLlmServer::start_texts(vec![
        run_greeting("run"),
        MockTurnReply::ToolCall {
            call_id: "delegate".to_owned(),
            name: "subagent".to_owned(),
            args: json!({ "agent": "explore", "task": "run the greet workflow" }),
        },
        text("CHILD_REPORT"),
        text("ALL_DONE"),
    ]);
    let fixture = TestFixture::new("saved-workflow-untrusted");
    fixture.configured_mock_server(&server.base_url());
    fixture.configure_scoped_value("approval.mode", "yolo", WriteScope::Project);
    save_in_project(&fixture, "greet", GREETING);
    fixture.run_exec(&["--allow-mutations", "run the greet workflow"]);
    let output = tool_output(&server, "run");
    assert!(output.contains("has not trusted it"), "{output}");
    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 4);
    let of_the_child = request_tool_names(&requests[2]);
    assert!(
        !of_the_child.contains(&"dynamic_workflow".to_owned()),
        "{of_the_child:?}"
    );
}
