use std::time::Duration;

use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::{Pty, mouse_click, text_position, wait_for, wait_for_screen};
use serde_json::json;

fn spawn_child(background: bool) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: "spawn-dock".to_owned(),
        name: "subagent".to_owned(),
        args: json!({
            "action": "spawn",
            "agent": "explore",
            "task": "look around",
            "description": "dock child",
            "background": background
        }),
    }
}

fn text(reply: &str) -> MockTurnReply {
    MockTurnReply::Text {
        text: reply.to_owned(),
        delay_ms: 0,
    }
}

fn click_text(pty: &mut Pty, needle: &str) {
    let screen = wait_for(pty, needle);
    let (x, y) = text_position(&screen, needle).unwrap();
    mouse_click(pty, x + 1, y);
}

fn fixture_with(tag: &str, server: &MockLlmServer) -> TestFixture {
    let fixture = TestFixture::new(tag);
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.configure_scoped_value("approval.mode", "yolo", WriteScope::Project);
    fixture
}

#[test]
fn clicking_the_dock_actions_does_what_their_labels_say() {
    let server = MockLlmServer::start_texts(vec![
        spawn_child(false),
        MockTurnReply::Status {
            status: 400,
            content_type: "application/json",
            body: "{\"error\":{\"message\":\"child request refused\"}}".to_owned(),
        },
        text("parent saw the failure"),
        MockTurnReply::Hold,
    ]);
    let fixture = fixture_with("subagent-dock-click", &server);
    let mut pty = fixture.spawn_tui(120, 32);
    wait_for(&mut pty, "Quick Start");
    pty.write("delegate\r").unwrap();
    wait_for(&mut pty, "parent saw the failure");

    click_text(&mut pty, "↓ tasks");
    click_text(&mut pty, "esc return");
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("esc return"),
        "dock loses focus after clicking return",
    );

    click_text(&mut pty, "↓ tasks");
    click_text(&mut pty, "r resume");
    server.wait_for_requests(4, Duration::from_secs(8));
    let resumed = server.captured_requests().pop().unwrap();
    assert!(
        resumed.contains("Previous execution stopped unexpectedly"),
        "{resumed}"
    );
    wait_for(&mut pty, "explore #2");
    server.release_holds();
}
