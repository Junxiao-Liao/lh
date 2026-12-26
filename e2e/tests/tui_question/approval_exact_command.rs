use lh_e2e::fixtures::{TestFixture, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, tool_output};
use lh_e2e::pty::{wait_for, wait_for_screen};
use serde_json::json;

use super::{final_text, spawn_asking, tool_call};

const REMEMBERED: &str = "echo one two 2>&1 | wc -w";

#[test]
fn a_command_with_a_pipe_is_remembered_word_for_word() {
    let fixture = TestFixture::new("approval-exact-command");
    let run =
        |call_id: &str, command: &str| tool_call(call_id, "bash", json!({ "command": command }));
    let longer = format!("{REMEMBERED}; echo more");
    let server = MockLlmServer::start(
        vec![
            run("first", REMEMBERED),
            run("again", REMEMBERED),
            run("longer", &longer),
            run("shorter", "echo one two 2>&1"),
            final_text("Understood."),
        ],
        "REVIEW\nruns a command",
    );
    let mut pty = spawn_asking(&fixture, &server, "allow_edits", (120, 36));
    wait_for(&mut pty, "/model");
    pty.write("count them\r").unwrap();
    let asked = wait_for(&mut pty, "enter confirm");
    assert!(asked.contains(REMEMBERED), "{asked}");
    assert!(
        asked.contains("always: exactly this command, in this project"),
        "{asked}"
    );
    pty.write("3\r").unwrap();

    let other = wait_for_screen(
        &mut pty,
        |text| text.contains("; echo more") && text.contains("enter confirm"),
        "a command that only starts the same is asked for",
    );
    assert!(!other.contains("the user rejected"), "{other}");
    assert!(tool_output(&server, "again").contains("exit 0"));
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |text| {
            text.lines().any(|line| line.trim() == "echo one two 2>&1")
                && text.contains("enter confirm")
        },
        "a part of the remembered command is asked for",
    );
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Understood.");

    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "Approvals");
    pty.write("\x1b[B").unwrap();
    wait_for(
        &mut pty,
        &format!("exactly `{REMEMBERED}`, in this project"),
    );
    let stored = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(query_strings(
            &fixture.project_config_db(),
            "SELECT argument_prefix FROM project_grant WHERE kind = 'command' AND program IS NULL",
        ));
    assert_eq!(stored, [REMEMBERED]);
}
