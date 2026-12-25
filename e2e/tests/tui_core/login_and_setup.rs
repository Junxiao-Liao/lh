use lh_e2e::fixtures::TestFixture;
use lh_e2e::pty::wait_for;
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
