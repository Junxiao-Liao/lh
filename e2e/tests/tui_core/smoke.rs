use std::time::Duration;

use lh_e2e::fixtures::{OFFICIAL_EXTENSION_NAMES, TestFixture};
use lh_e2e::mock_llm::MockChatServer;
use lh_e2e::pty::{
    line_containing, status_line, visible, wait_for, wait_for_screen, wait_for_visible,
};

use super::{configured_fixture, dismiss_setup, wait_for_exported_transcript};

#[test]
fn the_tui_starts_in_raw_mode_and_renders_the_shell() {
    let fixture = TestFixture::new("start");
    let mut pty = fixture.spawn_tui(80, 24);
    let onboarding_output = wait_for(&mut pty, "Setup Checklist");
    assert!(onboarding_output.contains("lh") && onboarding_output.contains("setup"));
    assert!(
        onboarding_output.contains("1. Provider") && onboarding_output.contains("Start chatting")
    );
    assert!(!onboarding_output.contains("Quick Start"));

    pty.write("\t").unwrap();
    assert!(wait_for(&mut pty, "Choose your primary model").contains("tab steps"));
    pty.write("\x1b[Z").unwrap();
    assert!(wait_for(&mut pty, "Connect a provider").contains("tab steps"));
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Setup Checklist");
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
fn setup_traverses_six_pages_with_seeded_no_auth_provider() {
    let fixture = TestFixture::new("setup-traversal");
    fixture.suppress_official_extensions();
    fixture.install_no_auth_provider_with_model_count_and_url_thinking(
        1,
        "http://127.0.0.1:9",
        false,
    );
    let mut pty = fixture.spawn_tui(80, 24);
    let hub = wait_for(&mut pty, "Setup Checklist");
    assert!(
        hub.contains("mock (connected)")
            && !hub.contains("/setup")
            && hub.contains("Start chatting")
    );

    pty.write("\r").unwrap();
    let provider = wait_for(&mut pty, "Connect a provider");
    assert!(provider.contains("Sign in to an installed provider") && provider.contains("ctrl+s"));
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Setup Checklist");

    pty.write("\x1b[B\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| s.contains("Choose your primary model") && s.contains("m1"),
        "model sub-page catalog",
    );
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Setup Checklist");

    pty.write("\x1b[B\r").unwrap();
    assert!(wait_for(&mut pty, "Review permission mode").contains("manual"));
    pty.write("\x1b[B\x1b").unwrap();
    assert!(!wait_for(&mut pty, "Setup Checklist").contains("Saved: permission mode updated"));
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Review permission mode");
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Saved: permission mode updated");

    pty.write("\x1b[B\r").unwrap();
    assert!(wait_for(&mut pty, "Choose file editing mode").contains("exact"));
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Setup Checklist");

    pty.write("\x1b[B\r").unwrap();
    let subagents = wait_for(&mut pty, "Subagent availability");
    assert!(subagents.contains("General subagent") && !subagents.contains("external ACP"));
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Setup Checklist");

    pty.write("\x1b[B\r").unwrap();
    let extensions = wait_for(&mut pty, "Add your own extension");
    for label in [
        "Custom LLM Provider",
        "Starter Lua Extension",
        "Install existing extension",
        "Build with lh",
    ] {
        assert!(extensions.contains(label), "missing {label}");
    }
    pty.write("\t").unwrap();
    pty.read_for(Duration::from_millis(120));
    assert!(
        line_containing(&pty.screen_text(), "Custom LLM Provider").is_some_and(|l| l.contains('▶'))
    );
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Setup Checklist");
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
    wait_for(&mut pty, "Setup Checklist");
    for _ in 0..5 {
        pty.write("\x1b[B").unwrap();
    }
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Add your own extension");
    pty.write("\x1b[B\r").unwrap();
    let form = wait_for(&mut pty, "Create Starter Lua Extension");
    assert!(form.contains("↑↓") && !form.contains("ctrl+enter"));
    pty.write("pty_tool").unwrap();
    for _ in 0..6 {
        pty.write("\x1b[B").unwrap();
    }
    pty.write("\r").unwrap();
    assert!(wait_for(&mut pty, "extension pty_tool ready").contains("Add your own extension"));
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
    wait_for(&mut pty, "Setup Checklist");
    dismiss_setup(&mut pty);
    pty.write("/help\r").unwrap();
    let output = visible(&wait_for_screen(
        &mut pty,
        |s| visible(s).contains("/login(/connect)"),
        "help login alias",
    ));
    assert!(
        output.contains("/effort(/thinking)")
            && output.contains("/resume(/session)")
            && output.contains("/skills")
    );
    pty.write("\x1b[6~\x1b[6~").unwrap();
    let scrolled = wait_for_visible(&mut pty, "cycle approval mode");
    assert!(!scrolled.contains("wordleft") && !scrolled.contains("deletebackward"));
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |s| !s.contains("keys & commands"),
        "Esc closes help",
    );
    pty.write("z").unwrap();
    wait_for_visible(&mut pty, "z");
    pty.write("?").unwrap();
    assert!(
        !wait_for_screen(&mut pty, |s| s.contains("z?"), "? inserted as text")
            .contains("keys & commands")
    );
    pty.write("\x1bOP!").unwrap();
    assert!(
        !wait_for_screen(&mut pty, |s| s.contains("z?!"), "F1 ignored").contains("keys & commands")
    );
}

#[test]
fn deep_research_warns_when_no_web_tools_are_installed() {
    let fixture = configured_fixture("deep-research-no-web-tools");
    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Quick Start");
    pty.write("/deep-research\r").unwrap();
    let screen = wait_for_screen(
        &mut pty,
        |s| visible(s).contains("Noweb_searchorweb_fetchextension"),
        "deep_research warning about missing web tools",
    );
    assert!(screen.contains("install or enable"));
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
        |screen| screen.contains("Answer ·") && screen.contains("BTW_REPLY"),
        "side question answer",
    );
    pty.write("\r").unwrap();
    pty.read_for(Duration::from_millis(250));
    assert!(pty.screen_text().contains("Answer ·"));
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Quick Start");

    pty.write("/login\r").unwrap();
    assert_eq!(wait_for(&mut pty, "mock").matches("● active").count(), 1);
    pty.write("\r").unwrap();
    assert!(wait_for(&mut pty, "ready to use").contains("press Esc to close"));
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
        |s| visible(s).contains("msgs") && visible(s).contains("open"),
        "resume metadata",
    );
    assert!(visible(&resume).contains("now") || visible(&resume).contains("mago"));
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |s| !s.contains("type to filter sessions"),
        "close resume",
    );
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
