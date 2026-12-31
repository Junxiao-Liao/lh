use lh_e2e::fixtures::{TestFixture, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use lh_e2e::pty::{Pty, wait_for, wait_for_screen};
use serde_json::{Value, json};

use super::{opened_session::text, run_screen::tui_fixture};

const BROKEN: &str = "
local first = agent{prompt = 'look', label = 'first'}
local second = agent{prompt = 'check ' .. first, label = 'second'}
return first .. second .. third";
const CORRECTED: &str = "
local first = agent{prompt = 'look', label = 'first'}
local second = agent{prompt = 'check ' .. first, label = 'second'}
local third = agent{prompt = 'combine', label = 'third'}
return table.concat({ first, second, third }, ' ')";
const BROKEN_GREETING: &str = "return 'hello ' .. nobody";
const CORRECTED_GREETING: &str = "return 'hello everybody'";

fn call(call_id: &str, arguments: Value) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: "dynamic_workflow".to_owned(),
        args: arguments,
    }
}

fn main_session(fixture: &TestFixture) -> String {
    let sessions = fixture.session_ids();
    let main = sessions.iter().find(|session| !session.starts_with("c-"));
    main.unwrap_or_else(|| panic!("{sessions:?}")).clone()
}

fn query(fixture: &TestFixture, sql: &str) -> Vec<String> {
    let database = fixture.session_db(&main_session(fixture));
    tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(query_strings(&database, sql))
}

fn only_run_id(fixture: &TestFixture) -> String {
    let runs = query(fixture, "SELECT run_id FROM dynamic_workflow_run");
    assert_eq!(runs.len(), 1, "{runs:?}");
    runs[0].clone()
}

fn trusted_scripts(fixture: &TestFixture) -> Vec<String> {
    let trusted =
        "SELECT extension_name FROM extension_trust WHERE extension_name LIKE 'dynamic-workflow:%'";
    tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(query_strings(&fixture.project_config_db(), trusted))
}

fn wait_for_question(pty: &mut Pty, question: &str) -> String {
    wait_for_screen(
        pty,
        |screen| screen.contains(question) && screen.contains("enter confirm"),
        question,
    )
}

#[test]
fn a_corrected_script_goes_on_with_the_reports_of_the_broken_one() {
    let server = MockLlmServer::start_texts(vec![
        call("broken", json!({ "name": "flow", "script": BROKEN })),
        text("one"),
        text("two"),
        text("IT_BROKE"),
    ]);
    let fixture = tui_fixture("workflow-corrected", &server, "yolo");
    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");
    pty.write("run it\r").unwrap();
    wait_for(&mut pty, "IT_BROKE");
    drop(pty);
    let broken = tool_output(&server, "broken");
    assert!(broken.contains("2 reports kept"), "{broken}");
    let run_id = only_run_id(&fixture);

    let server = MockLlmServer::start_texts(vec![
        call(
            "with-arguments",
            json!({ "resume": run_id, "script": CORRECTED, "arguments": { "who": "Ada" } }),
        ),
        call(
            "unknown",
            json!({ "resume": "wf-unknown", "script": CORRECTED }),
        ),
        call(
            "corrected",
            json!({ "resume": run_id, "script": CORRECTED }),
        ),
        text("three"),
        text("ALL_DONE"),
    ]);
    fixture.install_mock_provider(&server.base_url());
    let mut pty = fixture.spawn_tui_with_args(&["resume", "--last"], &[], 100, 30);
    wait_for(&mut pty, "IT_BROKE");
    pty.write("correct it\r").unwrap();
    wait_for(&mut pty, "ALL_DONE");
    drop(pty);
    let refused = tool_output(&server, "with-arguments");
    assert!(refused.contains("keeps its arguments"), "{refused}");
    let unknown = tool_output(&server, "unknown");
    assert!(unknown.contains("is not recorded"), "{unknown}");
    let corrected = tool_output(&server, "corrected");
    assert!(
        corrected.ends_with(&format!("{run_id} completed.\none two three")),
        "{corrected}"
    );
    assert_eq!(server.request_count(), 5);
    assert_eq!(only_run_id(&fixture), run_id);
    let stored = "SELECT script FROM dynamic_workflow_run WHERE script_changed_at_ms IS NOT NULL";
    assert_eq!(query(&fixture, stored), [CORRECTED]);
}

#[test]
fn the_corrected_text_of_a_trusted_project_script_needs_its_own_approval() {
    let server = MockLlmServer::start_texts(vec![
        call("greet", json!({ "saved": "greet" })),
        text("IT_BROKE"),
    ]);
    let fixture = tui_fixture("workflow-corrected-approval", &server, "manual");
    let scripts = fixture.root.join(".agents/dynamic_workflows");
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::write(scripts.join("greet.lua"), BROKEN_GREETING).unwrap();
    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");
    pty.write("run the greet workflow\r").unwrap();
    wait_for_question(&mut pty, "Trust greet?");
    pty.write("1\r").unwrap();
    wait_for_question(&mut pty, "Run the workflow greet?");
    pty.write("1\r").unwrap();
    wait_for(&mut pty, "IT_BROKE");
    drop(pty);
    let run_id = only_run_id(&fixture);
    let origin = "SELECT origin || ' ' || script FROM dynamic_workflow_run";
    let untouched = [format!("project {BROKEN_GREETING}")];
    assert_eq!(query(&fixture, origin), untouched);

    let correction = json!({ "resume": run_id, "script": CORRECTED_GREETING });
    let server = MockLlmServer::start_texts(vec![
        call("denied", correction.clone()),
        text("FIRST_DONE"),
        call("allowed", correction),
        text("SECOND_DONE"),
    ]);
    fixture.install_mock_provider(&server.base_url());
    let mut pty = fixture.spawn_tui_with_args(&["resume", "--last"], &[], 100, 30);
    wait_for(&mut pty, "IT_BROKE");
    pty.write("correct it\r").unwrap();
    wait_for_question(&mut pty, "Run the workflow greet?");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "FIRST_DONE");
    let denied = tool_output(&server, "denied");
    assert!(!denied.contains("completed."), "{denied}");
    assert_eq!(query(&fixture, origin), untouched);
    pty.write("again please\r").unwrap();
    wait_for_question(&mut pty, "Run the workflow greet?");
    pty.write("1\r").unwrap();
    wait_for(&mut pty, "SECOND_DONE");
    let allowed = tool_output(&server, "allowed");
    assert!(allowed.contains("hello everybody"), "{allowed}");

    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("running"),
        "the turn has ended",
    );
    pty.write("/dynamic-workflow\r").unwrap();
    wait_for(&mut pty, "project script");
    pty.write("\r").unwrap();
    let run = wait_for(&mut pty, "Script corrected");
    assert!(run.contains("hello everybody"), "{run}");
    drop(pty);
    assert_eq!(
        query(&fixture, origin),
        [format!("model {CORRECTED_GREETING}")]
    );
    assert_eq!(trusted_scripts(&fixture), ["dynamic-workflow:greet"]);
}
