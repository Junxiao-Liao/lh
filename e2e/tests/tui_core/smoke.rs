use std::time::Duration;

use lh_e2e::fixtures::{OFFICIAL_EXTENSION_NAMES, TestFixture, wait_for_project_config_value};
use lh_e2e::mock_llm::MockChatServer;
use lh_e2e::pty::{
    line_containing, status_line, visible, wait_for, wait_for_screen, wait_for_visible,
};

use super::{configured_fixture, dismiss_setup, wait_for_exported_transcript};

#[test]
fn the_tui_starts_in_raw_mode_and_renders_the_shell() {
    let fixture = TestFixture::new("start");
    let mut pty = fixture.spawn_tui(80, 24);
    let onboarding_output = wait_for(&mut pty, "Start chatting");
    assert!(onboarding_output.contains("lh › setup"));
    assert!(onboarding_output.contains("needs a provider and a model"));
    assert!(!onboarding_output.contains("Quick Start"));
    let output = dismiss_setup(&mut pty);
    assert!(output.contains("▶") && output.contains("/model"));
    assert!(!output.contains("f1 help"));

    let ext_root = fixture.roots().global_extensions_dir();
    for name in OFFICIAL_EXTENSION_NAMES {
        assert!(
            ext_root.join(name).join("extension.toml").is_file(),
            "first-run TUI auto-installs official extension {name}"
        );
    }
    assert!(fixture.roots().official_extensions_state_file().is_file());
    assert!(!fixture.root.join(".agents").exists());
}

#[test]
fn setup_opens_every_step_and_saves_only_what_is_chosen() {
    let fixture = TestFixture::new("setup-traversal");
    fixture.suppress_official_extensions();
    fixture.install_no_auth_provider_with_model_count_and_url_thinking(
        1,
        "http://127.0.0.1:9",
        false,
    );
    let mut pty = fixture.spawn_tui(80, 24);
    let hub = wait_for(&mut pty, "Start chatting");
    assert!(
        line_containing(&hub, "Provider").is_some_and(|row| row.contains("mock"))
            && !hub.contains("/setup"),
        "{hub}"
    );

    pty.write("\x1b[A\r").unwrap();
    wait_for(&mut pty, "+ Add custom provider");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Start chatting");

    pty.write("\x1b[B\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| s.contains("model · Primary") && s.contains("m1  mock"),
        "the models of the provider",
    );
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Start chatting");

    pty.write("\x1b[B\r").unwrap();
    wait_for(&mut pty, "● manual");
    pty.write("\x1b[B\x1b").unwrap();
    let kept = wait_for(&mut pty, "Start chatting");
    assert!(
        line_containing(&kept, "Approval mode").is_some_and(|row| row.contains("manual")),
        "Esc keeps the mode: {kept}"
    );
    pty.write("\r").unwrap();
    wait_for(&mut pty, "● manual");
    pty.write("\x1b[B\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| line_containing(s, "Approval mode").is_some_and(|row| row.contains("allow_edits")),
        "Enter saves the mode",
    );
    wait_for_project_config_value(&fixture, "approval.mode", Some("allow_edits"));

    pty.write("\x1b[B\r").unwrap();
    wait_for(&mut pty, "● exact");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Start chatting");

    pty.write("\x1b[B\r").unwrap();
    let extensions = wait_for(&mut pty, "› add an extension");
    for label in [
        "Model provider",
        "New Lua extension",
        "Install",
        "Build with lh",
    ] {
        assert!(extensions.contains(label), "missing {label}");
    }
    pty.write("\t").unwrap();
    pty.read_for(Duration::from_millis(120));
    assert!(line_containing(&pty.screen_text(), "Model provider").is_some_and(|l| l.contains('▶')));
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Start chatting");
}

#[test]
fn setup_extension_hub_creates_starter_lua_extension_from_form() {
    let fixture = TestFixture::new("starter-form");
    fixture.suppress_official_extensions();
    fixture.install_no_auth_provider_with_model_count_and_url_thinking(
        1,
        "http://127.0.0.1:9",
        false,
    );
    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Start chatting");
    pty.write("\x1b[F\x1b[A\r").unwrap();
    wait_for(&mut pty, "› add an extension");
    pty.write("\x1b[B\r").unwrap();
    let form = wait_for(&mut pty, "[ Create ]");
    assert!(form.contains("↑↓") && !form.contains("ctrl+enter"));
    pty.write("pty_tool").unwrap();
    for _ in 0..5 {
        pty.write("\x1b[B").unwrap();
    }
    pty.write("\r").unwrap();
    assert!(wait_for(&mut pty, "extension pty_tool ready").contains("› add an extension"));
    let manifest = fixture
        .roots()
        .global_extensions_dir()
        .join("pty_tool/extension.toml");
    assert!(
        std::fs::read_to_string(manifest)
            .unwrap()
            .contains("name = \"pty_tool\"")
    );
    assert!(
        fixture
            .roots()
            .global_extensions_dir()
            .join("pty_tool/main.lua")
            .is_file()
    );
}

#[test]
fn slash_help_opens_the_help_view_and_esc_closes_it() {
    let fixture = TestFixture::new("help");
    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Start chatting");
    dismiss_setup(&mut pty);
    pty.write("/help\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| {
            let shown = visible(screen);
            ["/login(/connect)", "/effort(/thinking)", "nextapprovalmode"]
                .iter()
                .all(|text| shown.contains(text))
        },
        "the commands with their other names and the keys",
    );
    pty.write("\x1b[F").unwrap();
    let scrolled = wait_for_visible(&mut pty, "/reload");
    assert!(scrolled.contains("/resume(/session)") && scrolled.contains("/skills"));
    assert!(!scrolled.contains("wordleft") && !scrolled.contains("deletebackward"));
    pty.write("\x1b").unwrap();
    wait_for_screen(&mut pty, |s| !s.contains("lh › help"), "Esc closes help");
    pty.write("z").unwrap();
    wait_for_visible(&mut pty, "z");
    pty.write("?").unwrap();
    assert!(
        !wait_for_screen(&mut pty, |s| s.contains("z?"), "? inserted as text")
            .contains("lh › help")
    );
    pty.write("\x1bOP!").unwrap();
    assert!(!wait_for_screen(&mut pty, |s| s.contains("z?!"), "F1 ignored").contains("lh › help"));
}

#[test]
fn the_deep_research_command_is_not_listed_and_names_the_app_that_has_it() {
    let fixture = configured_fixture("deep-research-moved");
    let mut pty = fixture.spawn_tui(120, 36);
    wait_for(&mut pty, "Quick Start");
    pty.write("/de").unwrap();
    let screen = wait_for_screen(&mut pty, |s| s.contains("/de"), "the typed command");
    assert!(!screen.contains("deep-research"), "{screen}");
    pty.write("ep-research why is the sky blue\r").unwrap();
    wait_for(
        &mut pty,
        "Deep research is now part of acpc. Start acpc and use /deep-research there.",
    );

    let skill_dir = fixture.root.join(".agents/skills/deep-research");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: deep-research\ndescription: My own research steps\n---\n\nLook closely.\n",
    )
    .unwrap();
    drop(pty);
    let mut pty = fixture.spawn_tui(120, 36);
    wait_for(&mut pty, "Quick Start");
    pty.write("/deep").unwrap();
    wait_for(&mut pty, "My own research steps");
}

#[test]
fn btw_login_resume_and_export_work() {
    let fixture = TestFixture::new("export-btw-resume");
    let server = MockChatServer::start(vec![
        "BTW_REPLY",
        "EXPORT_FIRST_REPLY",
        "EXPORT_SKILL_REPLY",
    ]);
    fixture.configured_mock_server(&server.base_url());
    let skill_dir = fixture.root.join(".agents/skills/export-skill");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(skill_dir.join("SKILL.md"), "---\nname: export-skill\ndescription: Export fixture\n---\n\nEXPORT_SKILL_EXPANDED_BODY marker.\n").unwrap();
    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Quick Start");

    pty.write("/btw hello\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("lh › btw") && screen.contains("BTW_REPLY"),
        "side question answer",
    );
    pty.write("\r").unwrap();
    pty.read_for(Duration::from_millis(250));
    assert!(pty.screen_text().contains("lh › btw"));
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Quick Start");

    pty.write("/login\r").unwrap();
    assert_eq!(wait_for(&mut pty, "mock").matches('┏').count(), 1);
    pty.write("\r").unwrap();
    wait_for(&mut pty, "mock needs no key");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Quick Start");

    pty.write("hello export\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| s.contains("EXPORT_FIRST_REPLY") && !status_line(s).contains("running"),
        "first reply",
    );
    pty.write("/export-skill export arguments\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| {
            s.contains("[skill export-skill]")
                && s.contains("EXPORT_SKILL_REPLY")
                && !status_line(s).contains("running")
        },
        "skill reply",
    );
    pty.write("/resume\r").unwrap();
    let resume = wait_for_screen(
        &mut pty,
        |s| visible(s).contains("messages") && visible(s).contains("lh›resume"),
        "resume metadata",
    );
    assert!(resume.contains("● open"), "{resume}");
    pty.write("\x1b").unwrap();
    wait_for_screen(&mut pty, |s| !s.contains("lh › resume"), "close resume");
    pty.write("/export\r").unwrap();
    let exported = wait_for_exported_transcript(&mut pty, &fixture.exports_dir());
    let markdown = std::fs::read_to_string(exported).unwrap();
    assert!(markdown.starts_with("# lh transcript"));
    assert!(
        markdown.contains("hello export") && markdown.contains("/export-skill export arguments")
    );
    assert!(
        !markdown.contains("<!-- lh-skill:v1") && !markdown.contains("EXPORT_SKILL_EXPANDED_BODY")
    );
}
