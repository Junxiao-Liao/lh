use std::time::Duration;

use lh_e2e::fixtures::{
    TestFixture, wait_for_project_config_condition, wait_for_project_config_value,
};
use lh_e2e::pty::{
    Pty, focused_pane_column, line_containing, mouse_click, mouse_drag, mouse_wheel_down,
    status_line, text_position, thumb_position, wait_for, wait_for_screen,
};

use super::configured_fixture;

#[test]
fn model_effort_slider_uses_horizontal_arrows_only() {
    let fixture = TestFixture::new("model-effort-arrows");
    fixture.suppress_official_extensions();
    fixture.install_no_auth_provider_with_model_count_and_url_thinking(
        1,
        "http://127.0.0.1:9",
        true,
    );
    fixture.configure_model_blocking("mock/m1");
    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Quick Start");
    pty.write("/model\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| {
            s.lines()
                .any(|l| l.contains("m1") && l.contains("low/medium/high"))
        },
        "model picker",
    );
    pty.write("\r").unwrap();
    let effort = wait_for(&mut pty, "esc back to models");
    assert!(effort.contains("←→") && !effort.contains("←→/↑↓"));
    pty.write("\x1b[B\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| !s.contains("model · Primary"),
        "effort commit",
    );
    wait_for_project_config_value(&fixture, "thinking", Some("0"));
    pty.kill();
    drop(pty);

    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Quick Start");
    pty.write("/model\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| {
            s.lines()
                .any(|l| l.contains("m1") && l.contains("low/medium/high"))
        },
        "model picker 2",
    );
    pty.write("\r").unwrap();
    wait_for(&mut pty, "esc back to models");
    pty.write("\x1b[C\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| !s.contains("model · Primary"),
        "right arrow commit",
    );
    wait_for_project_config_condition(
        &fixture,
        "thinking",
        |v| {
            v.and_then(|t| t.parse::<f64>().ok())
                .is_some_and(|v| v > 0.0)
        },
        "positive effort",
    );
}

fn wait_for_top_model(pty: &mut Pty, model: &str) -> String {
    wait_for_screen(
        pty,
        |screen| {
            let (_, picker) = screen.split_once("model · Primary").unwrap_or_default();
            picker
                .lines()
                .filter(|line| line.contains("mock"))
                .find_map(|line| line.split_whitespace().find(|word| is_model_name(word)))
                == Some(model)
        },
        &format!("{model} at the top of the list"),
    )
}

fn is_model_name(word: &str) -> bool {
    word.strip_prefix('m')
        .is_some_and(|number| number.parse::<u8>().is_ok())
}

fn picker_text_position(screen: &str, needle: &str) -> (usize, usize) {
    let (before, picker) = screen.split_once("model · Primary").unwrap();
    let (x, y) = text_position(picker, needle).unwrap();
    (x, before.matches('\n').count() + y)
}

#[test]
fn model_list_mouse_scroll_keeps_selection_until_row_is_clicked() {
    let setup_fixture = TestFixture::new("model-mouse-scroll-setup");
    setup_fixture.suppress_official_extensions();
    setup_fixture.install_no_auth_provider_with_model_count_and_url_thinking(
        30,
        "http://127.0.0.1:9",
        false,
    );
    let mut sp = setup_fixture.spawn_tui(80, 24);
    wait_for(&mut sp, "Start chatting");
    sp.write("\r").unwrap();
    let setup_model = wait_for_top_model(&mut sp, "m1");
    let (sx, sy) = text_position(&setup_model, "m1").unwrap();
    mouse_wheel_down(&mut sp, sx, sy);
    let setup_scrolled = wait_for_top_model(&mut sp, "m4");
    assert!(!line_containing(&setup_scrolled, "m4").is_some_and(|l| l.contains('▶')));
    drop(sp);
    drop(setup_fixture);

    let fixture = TestFixture::new("model-mouse-scroll");
    fixture.suppress_official_extensions();
    fixture.install_no_auth_provider_with_model_count_and_url_thinking(
        30,
        "http://127.0.0.1:9",
        false,
    );
    fixture.configure_model_blocking("mock/m1");
    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Quick Start");
    pty.write("/model\r").unwrap();
    let initial = wait_for_top_model(&mut pty, "m1");
    assert!(initial.contains("▶ ● m1"), "{initial}");
    assert!(status_line(&initial).contains("m1"));
    pty.write("\t").unwrap();
    pty.read_for(Duration::from_millis(120));
    let after_tab = pty.screen_text();
    let (_, picker) = after_tab.split_once("model · Primary").unwrap_or_default();
    assert!(line_containing(picker, "m1").is_some_and(|l| l.contains('▶')));
    let (m1_x, m1_y) = picker_text_position(&initial, "m1");
    mouse_wheel_down(&mut pty, m1_x, m1_y);
    let scrolled = wait_for_top_model(&mut pty, "m4");
    assert!(!line_containing(&scrolled, "m4").is_some_and(|l| l.contains('▶')));
    pty.write("\r").unwrap();
    wait_for_screen(&mut pty, |s| !s.contains("model · Primary"), "close picker");
    pty.write("/model\r").unwrap();
    let reopened = wait_for_screen(
        &mut pty,
        |s| {
            let (_, picker) = s.split_once("model · Primary").unwrap_or_default();
            line_containing(picker, "m1").is_some_and(|l| l.contains("▶ ● m1"))
        },
        "reopen m1",
    );
    let (m1_x, m1_y) = picker_text_position(&reopened, "m1");
    mouse_wheel_down(&mut pty, m1_x, m1_y);
    let scrolled_again = wait_for_top_model(&mut pty, "m4");
    let (track_x, _) = thumb_position(&scrolled_again).unwrap();
    let (_, bottom_y) = text_position(&scrolled_again, "m11").unwrap();
    mouse_click(&mut pty, track_x, bottom_y);
    let paged = wait_for_top_model(&mut pty, "m12");
    let (thumb_x, thumb_y) = thumb_position(&paged).unwrap();
    let (_, drag_bottom_y) = text_position(&paged, "m19").unwrap();
    mouse_drag(&mut pty, thumb_x, thumb_y, thumb_x, drag_bottom_y);
    let dragged = wait_for(&mut pty, "m29");
    let (m29_x, m29_y) = text_position(&dragged, "m29").unwrap();
    mouse_click(&mut pty, m29_x, m29_y);
    wait_for_screen(
        &mut pty,
        |s| line_containing(s, "m29").is_some_and(|l| l.contains('▶')),
        "click m29",
    );
    pty.write("\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| !s.contains("model · Primary") && status_line(s).contains("m29"),
        "commit m29",
    );
}

#[test]
fn config_model_protocol_override_steps_and_picks_inline() {
    let fixture = configured_fixture("config-model-protocol-inline");
    fixture.seed_model_protocol("mock/m1", "chat-completions");
    let mut pty = fixture.spawn_tui(120, 35);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "API format");
    pty.write("\x1b[C").unwrap();
    wait_for_screen(
        &mut pty,
        |s| focused_pane_column(s).is_some_and(|x| x > 20),
        "models body",
    );
    pty.write("\x1b[F\x1b[A\x1b[A").unwrap();
    assert!(wait_for(&mut pty, "‹ chat-completions ▾ ›").contains("mock/m1"));
    pty.write("\x1b[C").unwrap();
    wait_for(&mut pty, "‹ responses ▾ ›");
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    while fixture.read_model_protocol("mock/m1").as_deref() != Some("responses") {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(30));
    }
    pty.write("\r").unwrap();
    assert!(
        wait_for_screen(
            &mut pty,
            |s| s.contains("● responses") && s.contains("gemini"),
            "protocol dropdown"
        )
        .contains("auto")
    );
    pty.write("\x1b[B\x1b[B\r").unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    while fixture.read_model_protocol("mock/m1").as_deref() != Some("gemini") {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(30));
    }
    wait_for(&mut pty, "‹ gemini ▾ ›");
    for protocol in ["messages", "responses", "chat-completions"] {
        pty.write("\x1b[D").unwrap();
        wait_for(&mut pty, &format!("‹ {protocol} ▾ ›"));
    }
    pty.write("\x1b[D").unwrap();
    wait_for_screen(
        &mut pty,
        |s| s.contains("+ Set for one model") && !s.contains("‹ chat-completions ▾ ›"),
        "override removed",
    );
    assert_eq!(fixture.read_model_protocol("mock/m1"), None);
}
