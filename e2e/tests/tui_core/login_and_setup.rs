use lh_e2e::fixtures::TestFixture;
use lh_e2e::pty::{Pty, line_containing, wait_for, wait_for_screen};
use std::time::Duration;

const API_KEY_PROVIDER: &str = "name = \"keyed\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n\n[provider]\nid = \"keyed\"\nbase_url = \"http://127.0.0.1:9\"\nformat = \"chat-completions\"\n[provider.auth]\nkind = \"api-key\"\n[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\n";

fn fixture_with_keyed_provider(tag: &str) -> TestFixture {
    let fixture = TestFixture::new(tag);
    fixture.suppress_official_extensions();
    let source = fixture.write_extension("keyed-ext", API_KEY_PROVIDER, "return {}\n");
    fixture.install_extension(&source, None);
    fixture
}

#[test]
fn login_in_the_terminal_never_shows_the_key() {
    let fixture = fixture_with_keyed_provider("login-hidden");
    let mut login = fixture.spawn_tui_with_args(&["login", "keyed"], &[], 80, 10);
    wait_for(&mut login, "Enter API key for keyed:");
    login.write("made-up-key").unwrap();
    let while_typing = login.read_for(Duration::from_millis(300));
    assert!(!while_typing.contains("made-up-key"), "{while_typing}");
    login.write("\r").unwrap();
    let saved = wait_for(&mut login, "Saved credentials for keyed.");
    assert!(!saved.contains("made-up"), "{saved}");

    let mut cancelled = fixture.spawn_tui_with_args(&["login", "keyed"], &[], 80, 10);
    wait_for(&mut cancelled, "Enter API key for keyed:");
    cancelled.write("half\x1b").unwrap();
    let text = wait_for(&mut cancelled, "login cancelled");
    assert!(!text.contains("half"), "{text}");
}

#[test]
fn the_custom_provider_form_shows_every_choice_and_whole_errors() {
    let fixture = fixture_with_keyed_provider("custom-provider-form");
    let mut pty = fixture.spawn_tui(60, 20);
    wait_for(&mut pty, "Setup Checklist");
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Add custom provider");
    pty.write("\x1b[B\r").unwrap();
    let form = wait_for(&mut pty, "Create Custom Provider");
    for choice in ["Responses", "Chat Completions", "Messages", "Gemini"] {
        assert!(form.contains(choice), "missing {choice}: {form}");
    }
    let required = line_containing(&form, "Provider ID").unwrap();
    assert!(
        required.contains("deepseek, ollama, my-proxy") && !required.contains("default:"),
        "{required}"
    );
    assert!(form.contains("enter next"), "{form}");

    pty.write("-wrong").unwrap();
    pty.write(&"\x1b[B".repeat(7)).unwrap();
    let buttons = wait_for(&mut pty, "enter select");
    assert!(buttons.contains("[ Create & Reload ]"), "{buttons}");
    pty.write("\r").unwrap();
    let refused = wait_for_screen(
        &mut pty,
        |text| text.contains("must start with a"),
        "the error of the first wrong field",
    );
    assert!(refused.contains("'-' or '_'"), "{refused}");
    assert!(refused.contains("Base URL is required"), "{refused}");
    assert!(refused.contains("▶ Provider ID"), "{refused}");
}

fn selects_provider(pty: &Pty) -> bool {
    pty.reversed_text()
        .iter()
        .any(|row| row.contains("1. Provider"))
}

#[test]
fn enter_stays_in_setup_and_leaving_it_is_a_choice() {
    let fixture = fixture_with_keyed_provider("quit-setup");
    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Setup Checklist");
    assert!(selects_provider(&pty), "{:?}", pty.reversed_text());
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Quit setup?");
    pty.read_for(Duration::from_millis(200));
    assert!(!selects_provider(&pty), "{:?}", pty.reversed_text());
    pty.write("\r").unwrap();
    wait_for_screen(
        &mut pty,
        |text| text.contains("Setup Checklist") && !text.contains("Quit setup?"),
        "Enter keeps the setup open",
    );
    assert!(super::dismiss_setup(&mut pty).contains("/model"));
}
