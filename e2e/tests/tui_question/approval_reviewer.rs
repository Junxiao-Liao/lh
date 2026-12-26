use std::fs;

use lh_core::api::project_state::resolve_workspace_root;
use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, tool_output};
use lh_e2e::pty::wait_for;
use serde_json::json;

use super::{final_text, spawn_asking, tool_call};

#[test]
fn a_reviewer_whose_answer_changes_nothing_is_not_asked() {
    let fixture = TestFixture::new("reviewer-not-needed");
    let server = MockLlmServer::start(
        vec![
            tool_call(
                "create",
                "write",
                json!({ "path": "notes.txt", "content": "first line\n" }),
            ),
            final_text("Written."),
        ],
        "REVIEW\nneeds your decision",
    );
    let mut pty = spawn_asking(&fixture, &server, "auto", (100, 30));
    wait_for(&mut pty, "/model");
    pty.write("write it\r").unwrap();
    wait_for(&mut pty, "Written.");
    assert_eq!(
        fs::read_to_string(fixture.root.join("notes.txt")).unwrap(),
        "first line\n"
    );
    assert_eq!(server.reviewer_request_count(), 0);
}

#[test]
fn a_person_decides_when_the_reviewer_gives_no_answer() {
    let fixture = TestFixture::new("reviewer-broken");
    let project = resolve_workspace_root(&fixture.root).unwrap();
    let outside = project.parent().unwrap().join("outside.txt");
    fs::write(&outside, "content from outside\n").unwrap();
    let server = MockLlmServer::start(
        vec![
            tool_call("read", "read", json!({ "path": outside })),
            final_text("Understood."),
        ],
        "perhaps",
    );
    let mut pty = spawn_asking(&fixture, &server, "auto", (120, 30));
    wait_for(&mut pty, "/model");
    pty.write("read it\r").unwrap();
    let asked = wait_for(&mut pty, "enter confirm");
    assert!(
        asked.contains("The reviewer model gave no answer") && asked.contains("perhaps"),
        "{asked}"
    );
    assert_eq!(server.reviewer_request_count(), 2);
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Understood.");
    assert!(tool_output(&server, "read").contains("content from outside"));
}
