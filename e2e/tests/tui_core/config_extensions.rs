use std::time::Duration;

use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::TestFixture;
use lh_e2e::pty::{
    compact_screen, line_containing, mouse_click, text_position, wait_for, wait_for_screen,
};

use super::{active_x, configured_fixture, open_config};

#[test]
fn config_extensions_are_inline_and_diagnostics_only_show_orphans_when_present() {
    let fixture = TestFixture::new("config-extensions-contract");
    fixture.install_mock_provider("http://127.0.0.1:9");
    fixture.configure_model_blocking("mock/m1");
    fixture.configure_key("ext.ghost.flag", "true");
    let mut pty = fixture.spawn_tui(120, 34);
    let startup = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Quick Start") || screen.contains("unknown key"),
        "startup with an orphaned extension key",
    );
    assert!(startup.contains("Quick Start"));
    assert!(active_x(&open_config(&mut pty)) < 24);
    for _ in 0..4 {
        pty.write("\x1b[B").unwrap();
    }
    let extensions = wait_for(&mut pty, "Add your own extension");
    for needle in [
        "openai",
        "anthropic",
        "openrouter",
        "gemini",
        "web_fetch",
        "web_search",
    ] {
        assert!(
            extensions.contains(needle),
            "missing {needle}: {extensions:?}"
        );
    }
    pty.write("\x1b[C").unwrap();
    wait_for_screen(
        &mut pty,
        |s| text_position(s, "● active").is_some_and(|(x, _)| x > 24),
        "extensions body",
    );
    for _ in 0..6 {
        pty.write("\x1b[B").unwrap();
    }
    pty.write("\r").unwrap();
    let drawer = wait_for(&mut pty, "User-Agent");
    assert!(drawer.contains("web_fetch"));
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Add your own extension");
    pty.write("\x1b[D").unwrap();
    wait_for_screen(
        &mut pty,
        |s| text_position(s, "● active").is_some_and(|(x, _)| x < 24),
        "sidebar active",
    );
    pty.write("\x1b[F").unwrap();
    let diagnostics = wait_for(&mut pty, "Debug Log");
    assert!(
        diagnostics.contains("Orphaned Extension Settings")
            && diagnostics.contains("ext.ghost.flag")
    );
    assert!(!diagnostics.contains("Custom Keys"));
}

#[test]
fn config_diagnostics_orphaned_extension_keys_appear_only_when_present() {
    let fixture = configured_fixture("config-diagnostics-orphaned");
    fixture.configure_key("ext.ghost.flag", "true");
    let mut pty = fixture.spawn_tui(120, 35);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "Model + effort cascade");
    pty.write("\x1b[F").unwrap();
    wait_for_screen(
        &mut pty,
        |s| s.contains("Orphaned Extension Settings") && s.contains("ext.ghost.flag"),
        "orphaned key shown",
    );
    pty.write("\x1b[C").unwrap();
    wait_for_screen(
        &mut pty,
        |s| text_position(s, "● active").is_some_and(|(x, _)| x > 24),
        "diagnostics body",
    );
    pty.write("\x1b[F").unwrap();
    assert!(wait_for(&mut pty, "not declared by any loaded extension").contains("ext.ghost.flag"));
    pty.write("\x12").unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    loop {
        if fixture.project_config_value("ext.ghost.flag").is_none() {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "ctrl+r did not clear orphaned key"
        );
        std::thread::sleep(Duration::from_millis(30));
    }
    let cleaned = wait_for_screen(
        &mut pty,
        |s| s.contains("Debug Log") && !s.contains("Orphaned Extension Settings"),
        "orphan section hidden",
    );
    assert!(cleaned.contains("Max bytes"));
}

#[test]
fn config_extensions_single_page_with_inline_keys_and_callout() {
    let fixture = configured_fixture("config-extensions-flattened");
    let ext_src = fixture.write_extension(
        "mock-conf-ext",
        "name = \"mockconf\"\nversion = \"0.2.0\"\ndescription = \"Mock extension with config keys\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n\n[[config]]\nname = \"flag\"\ntype = \"bool\"\ndefault = \"false\"\ndescription = \"A boolean flag\"\n\n[[config]]\nname = \"endpoint\"\ntype = \"string\"\ndefault = \"\"\ndescription = \"A string endpoint\"\n",
        "local schema = { type = \"object\" }\nregister_tool(\"mock_only\", \"Mock only\", schema, function(args) return { scope = \"web\", exhaustive = false, results = {} } end, \"web_search\")\n",
    );
    fixture.install_extension(&ext_src, Some("mockconf"));
    let mut pty = fixture.spawn_tui(120, 35);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "Model + effort cascade");
    for _ in 0..4 {
        pty.write("\t").unwrap();
    }
    let page = wait_for_screen(
        &mut pty,
        |s| s.contains("Core & Providers") && s.contains("mockconf"),
        "extensions page",
    );
    assert!(page.contains("provider (mock)") && page.contains("mockprov"));
    pty.write("\x1b[C").unwrap();
    wait_for_screen(
        &mut pty,
        |s| text_position(s, "● active").is_some_and(|(x, _)| x > 24),
        "extensions body",
    );
    pty.write("\x1b[B").unwrap();
    assert!(
        wait_for_screen(
            &mut pty,
            |s| compact_screen(s).contains("Provider:mock(chat-completions)"),
            "provider callout"
        )
        .contains("mockprov")
    );
    pty.write("\x1b[B\r").unwrap();
    let drawer = wait_for_screen(
        &mut pty,
        |s| s.contains("flag") && s.contains("endpoint"),
        "extension drawer",
    );
    assert!(drawer.contains("mockconf"));
    pty.write("\x1b[B\r\x1b").unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    loop {
        if fixture.project_config_value("ext.mockconf.flag").as_deref() == Some("true") {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "inline bool key did not toggle to true"
        );
        std::thread::sleep(Duration::from_millis(30));
    }
}

#[test]
fn an_invalid_value_is_not_saved_and_leaves_the_extension_on() {
    let fixture = configured_fixture("config-invalid-value");
    assert!(
        fixture
            .run_lh(&["install", "official:web_fetch"])
            .status
            .success()
    );
    let mut pty = fixture.spawn_tui(80, 34);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "Model + effort cascade");
    pty.write("\t\t\t\t").unwrap();
    wait_for(&mut pty, "Add your own extension");
    pty.write("\x1b[F\r").unwrap();
    wait_for(&mut pty, "Max bytes");

    pty.write("\x1b[B\x1b[B\r").unwrap();
    pty.write(&"\x7f".repeat(8)).unwrap();
    pty.write("99\r").unwrap();
    wait_for(&mut pty, "value 99 is below minimum 1024");
    pty.write("\x1b[B\r").unwrap();
    pty.write(&"\x7f".repeat(8)).unwrap();
    pty.write("30\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| line_containing(s, "Timeout (s)").is_some_and(|line| line.contains("30")),
        "the new timeout",
    );
    pty.write("\x1b").unwrap();
    let page = wait_for_screen(
        &mut pty,
        |s| s.contains("applied web_fetch (project)"),
        "the settings are saved",
    );
    assert!(
        compact_screen(&page).contains("Maxbytesnotsaved:value99isbelowminimum1024"),
        "{page}"
    );
    let row = line_containing(&page, "▶ web_fetch").unwrap();
    assert!(row.contains("[on]"), "{page}");
    assert_eq!(
        fixture.project_config_value("ext.web_fetch.timeout_secs"),
        Some("30".to_owned())
    );
    assert_eq!(
        fixture.project_config_value("ext.web_fetch.max_bytes"),
        None
    );
    let listed = fixture.run_lh(&["ext", "list"]);
    let listed = String::from_utf8(listed.stdout).unwrap();
    let web_fetch = line_containing(&listed, "web_fetch").unwrap();
    assert!(web_fetch.contains("[on]"), "{listed}");
}

#[test]
fn clicking_a_scope_decides_where_the_open_extension_settings_are_saved() {
    let fixture = configured_fixture("config-scope-click");
    assert!(
        fixture
            .run_lh(&["install", "official:web_fetch"])
            .status
            .success()
    );
    let mut pty = fixture.spawn_tui(80, 34);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "Model + effort cascade");
    pty.write("\t\t\t\t").unwrap();
    wait_for(&mut pty, "Add your own extension");
    pty.write("\x1b[F\r").unwrap();
    let settings = wait_for(&mut pty, "Timeout (s)");

    let (x, y) = text_position(&settings, "[global]").unwrap();
    mouse_click(&mut pty, x + 1, y);
    pty.write("\x1b[B\x1b[B\x1b[B\r").unwrap();
    pty.write("\x7f\x7f45\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| line_containing(s, "Timeout (s)").is_some_and(|line| line.contains("45")),
        "the new timeout",
    );
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "applied web_fetch (global)");
    assert_eq!(
        fixture.scoped_config_value("ext.web_fetch.timeout_secs", WriteScope::Project),
        None
    );
    assert_eq!(
        fixture.scoped_config_value("ext.web_fetch.timeout_secs", WriteScope::Global),
        Some("45".to_owned())
    );
}

#[test]
fn turning_on_a_config_key_adds_the_tool_that_depends_on_it() {
    let fixture = configured_fixture("config-extension-tool-condition");
    let source = fixture.write_extension(
        "switchable-ext",
        "name = \"switchable\"\nversion = \"0.1.0\"\ndescription = \"Switchable tools\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n\n[[config]]\nname = \"extra\"\ntype = \"bool\"\ndefault = \"false\"\ndescription = \"Offer the extra tool\"\n",
        "local schema = { type = \"object\" }\nregister_tool(\"steady_tool\", \"Always there\", schema, function() return \"ok\" end)\nregister_tool(\"extra_tool\", \"Only with extra\", schema, function() return \"ok\" end, { enabled_when = { extra = true } })\n",
    );
    fixture.install_extension(&source, None);
    let mut pty = fixture.spawn_tui(120, 35);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "Model + effort cascade");
    for _ in 0..4 {
        pty.write("\t").unwrap();
    }
    wait_for(&mut pty, "switchable");
    pty.write("\x1b[C\x1b[F").unwrap();
    let before = wait_for(&mut pty, "steady_tool");
    assert!(
        !before.contains("extra_tool") && !before.contains("2 tools"),
        "{before}"
    );
    pty.write("\r").unwrap();
    wait_for(&mut pty, "▶ Enabled");
    pty.write("\x1b[B").unwrap();
    wait_for(&mut pty, "▶ extra");
    pty.write("\r\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("switchable") && screen.contains("2 tools"),
        "the dependent tool after its key was turned on",
    );
    assert_eq!(
        fixture
            .project_config_value("ext.switchable.extra")
            .as_deref(),
        Some("true")
    );
}
