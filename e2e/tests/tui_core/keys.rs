use std::time::Duration;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::MockChatServer;
use lh_e2e::pty::{CellBg, mouse_move, status_line, wait_for, wait_for_screen};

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
        |s| s.contains(".agents/skills/round-five-catalog/SKILL.md"),
        "skills overlay",
    );
    assert!(skills.contains("A catalog fixture") && skills.contains("move"));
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
            |s| backgrounded(s) || s.contains("no running command to background"),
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
    let expected = Some(CellBg::Indexed(238));
    mouse_move(&mut hp, first + 3, row + 1);
    hp.wait_for_condition(
        |p| {
            let st = p.row_style(row);
            st.len() > last && (first..=last).all(|c| st[c].0 == expected)
        },
        "hover paints span",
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
        |p| {
            let st = p.row_style(row);
            (first..=last).all(|c| st[c].0 != expected)
        },
        "hover clears",
        Duration::from_secs(3),
    )
    .unwrap();
}
