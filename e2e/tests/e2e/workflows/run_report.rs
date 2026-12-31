use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use lh_e2e::pty::wait_for;
use serde_json::json;

use super::{opened_session::text, run_screen::tui_fixture};

const MANY_FAILURES: &str = "
local kept = agent{prompt = 'look', label = 'good'}
for number = 1, 12 do
  agent{prompt = 'look', label = 'bad ' .. number, ['un' .. string.rep('known', 100)] = 1}
end
error('the script broke')";
const ALL_FINE: &str = "return agent{prompt = 'look', label = 'good'}";

fn run_script(call_id: &str, script: &str) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: "dynamic_workflow".to_owned(),
        args: json!({ "name": "flow", "script": script }),
    }
}

#[test]
fn the_result_names_failed_agents_and_what_a_resume_keeps() {
    let server = MockLlmServer::start_texts(vec![
        run_script("broken", MANY_FAILURES),
        text("GOOD_REPORT"),
        run_script("fine", ALL_FINE),
        text("GOOD_REPORT"),
        text("ALL_DONE"),
    ]);
    let fixture = tui_fixture("workflow-run-report", &server, "yolo");
    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");
    pty.write("look at it\r").unwrap();
    wait_for(&mut pty, "ALL_DONE");
    let broken = tool_output(&server, "broken");
    for shown in [
        " failed.\nfailed 12/13:\n- bad 1: unknown agent options: unknown",
        " … ",
        "model, phase, prompt, schema\n- bad 10: unknown",
        "- … 2 more\n1 reports kept; resume continues this run",
        "script:6: the script broke",
    ] {
        assert!(broken.contains(shown), "{shown:?} is missing: {broken}");
    }
    assert!(!broken.contains("- bad 11"), "{broken}");
    let fine = tool_output(&server, "fine");
    assert!(fine.ends_with(" completed.\nGOOD_REPORT"), "{fine}");
}
