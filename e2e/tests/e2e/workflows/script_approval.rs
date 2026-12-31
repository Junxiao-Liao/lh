use lh_e2e::mock_llm::MockLlmServer;
use lh_e2e::pty::{wait_for, wait_for_screen};

use super::{
    opened_session::text,
    run_screen::{call_workflow, click_text, tui_fixture},
};

fn long_script() -> String {
    let remarks: String = (0..1_500)
        .map(|line| format!("-- remark {line}\n"))
        .collect();
    format!(
        "local args = ...\nphase('look')\n-- phase('not a phase')\n{remarks}phase('check')\nreturn 'the script ran'"
    )
}

#[test]
fn a_workflow_is_approved_from_its_overview_and_the_whole_script_can_be_read_first() {
    let server = MockLlmServer::start_texts(vec![
        call_workflow("long-review", &long_script()),
        text("all done"),
    ]);
    let fixture = tui_fixture("workflow-approval", &server, "manual");
    let mut pty = fixture.spawn_tui(60, 20);
    wait_for(&mut pty, "Quick Start");
    pty.write("review it\r").unwrap();
    let overview = wait_for(&mut pty, "Run the workflow long-review?");
    for shown in [
        "phases: look · check",
        "arguments: {\"path\":\"src/a.rs\"}",
        "script: 1505 lines",
        "3 show script",
    ] {
        assert!(overview.contains(shown), "{shown} is missing:\n{overview}");
    }
    assert!(!overview.contains("remark 0"), "{overview}");

    click_text(&mut pty, "show script");
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("3 hide script") && screen.contains("enter confirm"),
        "the script is shown and keys are accepted",
    );
    for _ in 0..600 {
        if pty.screen_text().contains("return 'the script ran'") {
            break;
        }
        pty.write("\x1b[6~").unwrap();
        pty.read_for(std::time::Duration::from_millis(10));
    }
    let end = wait_for(&mut pty, "return 'the script ran'");
    assert!(end.contains("remark 1499"), "{end}");
    assert_eq!(server.request_count(), 1, "nothing was approved yet");

    pty.write("3\r").unwrap();
    wait_for(&mut pty, "3 show script");
    pty.write("1\r").unwrap();
    wait_for(&mut pty, "all done");
    let requests = server.captured_requests().join("\n");
    assert!(requests.contains("the script ran"), "{requests}");
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("Run the workflow"),
        "the question closes",
    );
}
