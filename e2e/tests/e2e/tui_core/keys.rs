use std::time::Duration;

use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockChatServer, MockLlmServer, MockTurnReply};
use lh_e2e::pty::{
    line_containing, mouse_move, status_line, system_path, wait_for, wait_for_screen,
};

use super::clear_composer;

#[test]
fn skills_catalog_prefill_completion_and_file_completion_work() {
    let fixture = TestFixture::new("skills-completion");
    let skill_dir = fixture.root.join(".agents/skills/round-five-catalog");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(skill_dir.join("SKILL.md"), "---\nname: round-five-catalog\ndescription: A catalog fixture\n---\n\nSkill catalog fixture instructions.\n").unwrap();
    std::fs::write(fixture.root.join(".gitignore"), "tmp/\n").unwrap();
    let tmp_dir = fixture.root.join("tmp");
    std::fs::create_dir_all(&tmp_dir).unwrap();
    std::fs::write(
        tmp_dir.join(".round-five-ignore-target.txt"),
        "FILE_CONTENT_SENTINEL_9431\n",
    )
    .unwrap();
    let server = MockChatServer::start(vec!["FILE_REFERENCE_REPLY"]);
    fixture.configured_mock_server(&server.base_url());

    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Quick Start");
    pty.write("/skills\r").unwrap();
    let skills = wait_for_screen(
        &mut pty,
        |s| s.contains(&system_path(".agents/skills/round-five-catalog/SKILL.md")),
        "skills overlay",
    );
    assert!(skills.contains("A catalog fixture") && skills.contains("enter use"));
    pty.write("\r").unwrap();
    let prefilled = wait_for_screen(
        &mut pty,
        |s| s.contains("Quick Start") && s.contains("/round-five-catalog"),
        "skills prefill",
    );
    assert!(!prefilled.contains("Skill catalog fixture instructions"));

    clear_composer(&mut pty);
    pty.write("/round-five-cat").unwrap();
    wait_for_screen(
        &mut pty,
        |s| s.contains("Commands") && s.contains("/round-five-catalog"),
        "skill popup",
    );
    pty.write("\t").unwrap();
    wait_for_screen(
        &mut pty,
        |s| !s.contains("Commands") && s.contains("/round-five-catalog"),
        "Tab skill",
    );

    clear_composer(&mut pty);
    pty.write("@tmp/.round-five-ignore-tar").unwrap();
    wait_for_screen(
        &mut pty,
        |s| s.contains("Files") && s.contains("tmp/.round-five-ignore-target.txt"),
        "file popup",
    );
    pty.write("\tx").unwrap();
    wait_for_screen(
        &mut pty,
        |s| !s.contains("Files") && s.contains("@tmp/.round-five-ignore-target.txt"),
        "Tab file",
    );
    pty.write("\x7f\x7f").unwrap();
    wait_for_screen(
        &mut pty,
        |s| s.contains("Files") && s.contains("tmp/.round-five-ignore-target.txt"),
        "reopen file popup",
    );
    pty.write("\t").unwrap();
    let reaccepted = wait_for_screen(
        &mut pty,
        |s| !s.contains("Files") && s.contains("@tmp/.round-five-ignore-target.txt"),
        "reaccept",
    );
    assert_eq!(
        reaccepted
            .matches("@tmp/.round-five-ignore-target.txt")
            .count(),
        1
    );
    pty.write("\r").unwrap();
    wait_for(&mut pty, "FILE_REFERENCE_REPLY");
    let requests = server.recorded_requests();
    assert!(
        requests[0].contains("@tmp/.round-five-ignore-target.txt")
            && !requests[0].contains("FILE_CONTENT_SENTINEL_9431")
    );
}

#[test]
fn running_foreground_bash_shows_ctrl_b_hint_and_hover_highlight_tracks_span() {
    let fixture = TestFixture::new("ctrl-b-hover");
    let server = MockChatServer::start_tool_then_text(
        "call-sleep",
        "bash",
        serde_json::json!({ "command": "sleep 30" }),
        "SLEEP_BACKGROUNDED_DONE",
    );
    fixture.configured_mock_server(&server.base_url());
    fixture.configure_key("approval.mode", "yolo");
    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Quick Start");
    pty.write("START_SLEEP\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| s.contains("ctrl+b bg") && status_line(s).contains("running"),
        "ctrl+b hint",
    );

    let backgrounded = |s: &str| {
        s.contains("SLEEP_BACKGROUNDED_DONE")
            && s.lines()
                .any(|l| l.contains("yolo · m1") && !l.contains("running"))
            && !s.contains("ctrl+b bg")
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    loop {
        pty.write("\x02").unwrap();
        let _ = pty.wait_for_screen(
            |s| backgrounded(s) || s.contains("no running command"),
            "ctrl+b",
            Duration::from_millis(300),
        );
        if backgrounded(&pty.screen_text()) {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "ctrl+b timed out: {:?}",
            pty.screen_text()
        );
    }

    let hover_fixture = TestFixture::new("hover-highlight");
    let hover_server = MockChatServer::start_tool_then_text(
        "call-hover",
        "bash",
        serde_json::json!({ "command": "echo hover-output-marker" }),
        "HOVER_REPLY_DONE",
    );
    hover_fixture.configured_mock_server(&hover_server.base_url());
    hover_fixture.configure_key("approval.mode", "yolo");
    let mut hp = hover_fixture.spawn_tui(80, 24);
    wait_for(&mut hp, "Quick Start");
    hp.write("RUN_HOVER_ECHO\r").unwrap();
    wait_for_screen(
        &mut hp,
        |s| s.contains("HOVER_REPLY_DONE") && !status_line(s).contains("running"),
        "hover done",
    );
    let screen = hp.screen_text();
    let lines: Vec<&str> = screen.lines().collect();
    let row = lines
        .iter()
        .position(|l| l.contains("bash echo hover-output-marker"))
        .unwrap();
    let visible_cols: Vec<usize> = lines[row]
        .chars()
        .enumerate()
        .filter_map(|(i, c)| (!c.is_whitespace()).then_some(i))
        .collect();
    let (first, last) = (visible_cols[0], *visible_cols.last().unwrap());
    let whole_span: Vec<usize> = (first..=last).collect();
    mouse_move(&mut hp, first + 3, row + 1);
    hp.wait_for_condition(
        |p| p.underlined_columns(row) == whole_span,
        "hover underlines the whole span",
        Duration::from_secs(3),
    )
    .unwrap();
    let composer_row = lines
        .iter()
        .enumerate()
        .rev()
        .find(|(_, l)| l.trim_start().starts_with('▶') || l.trim().is_empty())
        .map_or(lines.len() - 2, |(i, _)| i);
    mouse_move(&mut hp, 4, composer_row + 1);
    hp.wait_for_condition(
        |p| p.underlined_columns(row).is_empty(),
        "hover clears",
        Duration::from_secs(3),
    )
    .unwrap();
}

fn text_reply(text: &str) -> MockTurnReply {
    MockTurnReply::Text {
        text: text.to_owned(),
        delay_ms: 0,
    }
}

#[test]
fn ultracode_badge_renders_only_when_ultracode_is_active_and_survives_resume() {
    let server = MockLlmServer::start_texts(vec![
        text_reply("FIRST_REPLY"),
        text_reply("SECOND_REPLY"),
        text_reply("THIRD_REPLY"),
    ]);
    let fixture = TestFixture::new("ultracode-badge");
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.configure_scoped_value("approval.mode", "manual", WriteScope::Project);

    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");

    pty.write("ultracode the parser\r").unwrap();
    let first = wait_for_screen(
        &mut pty,
        |s| s.contains("FIRST_REPLY") && !status_line(s).contains("running"),
        "first ultracode reply",
    );
    let first_line = line_containing(&first, "▶ ultracode the parser").unwrap();
    assert!(
        first_line.contains("[ultracode]"),
        "expected inline ultracode badge on sent message:\n{first}"
    );

    pty.write("ultracode").unwrap();
    wait_for(&mut pty, "backspace turns it off");
    pty.write("\x7f is just a word\r").unwrap();
    let second = wait_for_screen(
        &mut pty,
        |s| s.contains("SECOND_REPLY") && !status_line(s).contains("running"),
        "dismissed ultracode reply",
    );
    let dismissed_line = line_containing(&second, "▶ ultracode is just a word").unwrap();
    assert!(
        !dismissed_line.contains("[ultracode]"),
        "dismissed ultracode message must not show badge:\n{second}"
    );
    assert_eq!(second.matches("[ultracode]").count(), 1, "{second}");

    drop(pty);

    let mut resumed = fixture.spawn_tui_with_args(&["resume", "--last"], &[], 60, 20);
    let narrow = wait_for_screen(
        &mut resumed,
        |s| s.contains("SECOND_REPLY") && s.contains("▶ ultracode the parser"),
        "resumed narrow transcript",
    );
    assert_eq!(narrow.matches("[ultracode]").count(), 1, "{narrow}");
    assert!(
        line_containing(&narrow, "▶ ultracode the parser")
            .unwrap()
            .contains("[ultracode]"),
        "resumed ultracode message lost badge at 60 cols:\n{narrow}"
    );
    assert!(
        !line_containing(&narrow, "▶ ultracode is just a word")
            .unwrap()
            .contains("[ultracode]"),
        "resumed dismissed message gained badge:\n{narrow}"
    );

    let long_prompt = "ultracode refactor the whole scheduler and renderer cleanly";
    resumed.write(&format!("{long_prompt}\r")).unwrap();
    let after_long = wait_for_screen(
        &mut resumed,
        |s| s.contains("THIRD_REPLY") && !status_line(s).contains("running"),
        "long ultracode reply at 60 cols",
    );
    assert!(after_long.contains("[ultracode]"), "{after_long}");
    let lines: Vec<&str> = after_long.lines().collect();
    let long_tail = lines
        .iter()
        .position(|line| line.contains("cleanly"))
        .unwrap_or_else(|| panic!("missing wrapped prompt tail:\n{after_long}"));
    assert!(
        lines
            .get(long_tail + 1)
            .is_some_and(|line| line.starts_with("  [ultracode]")),
        "expected [ultracode] cleanly on its own indented line below long prompt:\n{after_long}"
    );
    assert!(
        !after_long.contains("…"),
        "unexpected truncation on narrow ultracode badge:\n{after_long}"
    );
}
