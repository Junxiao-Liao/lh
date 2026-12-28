use lh_e2e::failure_details::ShownChild;
use lh_e2e::fixtures::TestFixture;
use lh_e2e::pty::{Pty, line_containing, wait_for, wait_for_screen};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    process::Stdio,
    time::Duration,
};

const API_KEY_PROVIDER: &str = "name = \"keyed\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n\n[provider]\nid = \"keyed\"\nbase_url = \"http://127.0.0.1:9\"\nformat = \"chat-completions\"\n[provider.auth]\nkind = \"api-key\"\n[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\n";

const SIGNED_IN_PROVIDER: &str = "name = \"signed\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n\n[provider]\nid = \"signed\"\nbase_url = \"http://127.0.0.1:9\"\nformat = \"responses\"\n[provider.auth]\nkind = \"login\"\nflow = \"openai-subscription\"\n[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\n";

fn fixture_with_browser_sign_in(tag: &str) -> TestFixture {
    let fixture = TestFixture::new(tag);
    fixture.suppress_official_extensions();
    let source = fixture.write_extension("signed-ext", SIGNED_IN_PROVIDER, "return {}\n");
    fixture.install_extension(&source, None);
    fixture
}

fn value_after<'a>(url: &'a str, name: &str) -> &'a str {
    let start = url.find(name).unwrap() + name.len();
    url[start..].split(['&', '%']).next().unwrap()
}

fn callback_port(url: &str) -> u16 {
    value_after(url, "redirect_uri=http%3A%2F%2F127.0.0.1%3A")
        .parse()
        .unwrap()
}

fn visit(port: u16, path: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(stream, "GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

#[test]
fn only_the_answer_to_this_sign_in_ends_it() {
    let fixture = fixture_with_browser_sign_in("sign-in-visitors");
    let mut login = fixture
        .command(&["login", "signed"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let url = BufReader::new(login.stdout.take().unwrap())
        .lines()
        .map(Result::unwrap)
        .find(|line| line.contains("redirect_uri="))
        .unwrap();
    let port = callback_port(&url);
    let state = value_after(&url, "&state=");
    let _idle = TcpStream::connect(("127.0.0.1", port)).unwrap();
    assert!(visit(port, "/favicon.ico").starts_with("HTTP/1.1 404"));
    let other = visit(port, "/auth/callback?code=x&state=other");
    assert!(other.contains("another sign-in"), "{other}");
    let refused = visit(
        port,
        &format!("/auth/callback?error=access_denied&state={state}"),
    );
    assert!(refused.contains("denied: access_denied"), "{refused}");
    let ended = login.shown_wait_with_output().unwrap();
    assert!(!ended.status.success());
    let errors = String::from_utf8_lossy(&ended.stderr);
    assert!(errors.contains("denied: access_denied"), "{errors}");
}

#[test]
fn leaving_the_sign_in_ends_it_without_an_error() {
    let fixture = fixture_with_browser_sign_in("sign-in-left");
    let mut pty = fixture.spawn_tui(1000, 24);
    super::dismiss_setup(&mut pty);
    pty.write("/login signed\r").unwrap();
    wait_for(&mut pty, "lh › login");
    pty.write("\r").unwrap();
    let shown = wait_for(&mut pty, "redirect_uri=");
    let port = callback_port(&shown);
    assert!(visit(port, "/favicon.ico").starts_with("HTTP/1.1 404"));
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("redirect_uri="),
        "the page before the sign-in",
    );
    let left = pty.read_for(Duration::from_millis(500));
    assert!(!left.contains("failed"), "{left}");
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
}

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
    wait_for(&mut login, "API key for keyed:");
    login.write("made-up-key").unwrap();
    let while_typing = login.read_for(Duration::from_millis(300));
    assert!(!while_typing.contains("made-up-key"), "{while_typing}");
    login.write("\r").unwrap();
    let saved = wait_for(&mut login, "saved the API key for keyed");
    assert!(!saved.contains("made-up"), "{saved}");

    let mut cancelled = fixture.spawn_tui_with_args(&["login", "keyed"], &[], 80, 10);
    wait_for(&mut cancelled, "API key for keyed:");
    cancelled.write("half\x1b").unwrap();
    let text = wait_for(&mut cancelled, "login cancelled");
    assert!(!text.contains("half"), "{text}");
}

#[test]
fn the_custom_provider_form_shows_every_choice_and_whole_errors() {
    let fixture = fixture_with_keyed_provider("custom-provider-form");
    let mut pty = fixture.spawn_tui(60, 20);
    wait_for(&mut pty, "Start chatting");
    pty.write("\r").unwrap();
    wait_for(&mut pty, "+ Add custom provider");
    pty.write("\x1b[A\r").unwrap();
    let form = wait_for(&mut pty, "Provider ID *");
    for choice in ["Responses", "Chat Completions", "Messages", "Gemini"] {
        assert!(form.contains(choice), "missing {choice}: {form}");
    }
    let required = line_containing(&form, "Provider ID").unwrap();
    assert!(
        required.contains("deepseek, ollama, my-proxy"),
        "{required}"
    );
    assert!(form.contains("enter next"), "{form}");

    pty.write("- -").unwrap();
    pty.write(&"\x1b[B".repeat(7)).unwrap();
    let buttons = wait_for(&mut pty, "enter select");
    assert!(buttons.contains("[ Add ]"), "{buttons}");
    pty.write("\r").unwrap();
    let refused = wait_for_screen(
        &mut pty,
        |text| text.contains("cannot be empty"),
        "the error of the first wrong field",
    );
    assert!(refused.contains("Base URL is required"), "{refused}");
    assert!(refused.contains("▶ Provider ID"), "{refused}");
}

#[test]
fn the_custom_provider_form_completes_what_was_typed() {
    let fixture = fixture_with_keyed_provider("custom-provider-typed");
    let extensions = fixture.roots().global_dir().join("extensions");
    let other = extensions.join("taken");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("main.lua"), "register_everything()\n").unwrap();
    let mut pty = fixture.spawn_tui(100, 40);
    wait_for(&mut pty, "Start chatting");
    pty.write("\r").unwrap();
    wait_for(&mut pty, "+ Add custom provider");
    pty.write("\x1b[A\r").unwrap();
    wait_for(&mut pty, "Provider ID *");
    pty.write("Taken").unwrap();
    pty.write("\x1b[B\x1b[B").unwrap();
    pty.write("localhost:11434/v1/").unwrap();
    pty.write("\x1b[B\x1b[Bsome-model").unwrap();
    pty.write(&"\x1b[B".repeat(3)).unwrap();
    wait_for(&mut pty, "enter select");
    pty.write("\r").unwrap();
    wait_for(&mut pty, "is another extension");
    assert_eq!(
        std::fs::read_to_string(other.join("main.lua")).unwrap(),
        "register_everything()\n"
    );
}

fn selects_provider(pty: &Pty) -> bool {
    pty.reversed_text()
        .iter()
        .any(|row| row.contains("▶ Provider"))
}

#[test]
fn enter_stays_in_setup_and_leaving_it_is_a_choice() {
    let fixture = fixture_with_keyed_provider("quit-setup");
    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Start chatting");
    assert!(selects_provider(&pty), "{:?}", pty.reversed_text());
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Quit setup?");
    pty.read_for(Duration::from_millis(200));
    assert!(!selects_provider(&pty), "{:?}", pty.reversed_text());
    pty.write("\r").unwrap();
    wait_for_screen(
        &mut pty,
        |text| text.contains("Start chatting") && !text.contains("Quit setup?"),
        "Enter keeps the setup open",
    );
    assert!(super::dismiss_setup(&mut pty).contains("/model"));
}
