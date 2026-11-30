#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::{sync::Mutex, time::Duration};

use common::pty::{Pty, strip_ansi};

static SERIAL: Mutex<()> = Mutex::new(());

fn visible(text: &str) -> String {
    strip_ansi(text).chars().filter(|c| !c.is_whitespace()).collect()
}

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_lh")
}

struct Fixture {
    root: std::path::PathBuf,
    home: std::path::PathBuf,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let base = std::env::temp_dir().join(format!(
            "lh-pty-{}-{}-{}",
            tag,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let root = base.join("project");
        let home = base.join("home");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(root.join("AGENTS.md"), "# test\n").unwrap();
        Self { root, home }
    }

    fn spawn(&self) -> Pty {
        Pty::spawn(
            binary(),
            &[],
            &[("HOME", self.home.to_str().unwrap()), ("TERM", "xterm-256color")],
            &self.root,
        )
        .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(base) = self.root.parent() {
            let _ = std::fs::remove_dir_all(base);
        }
    }
}

fn dismiss_setup(pty: &mut Pty) -> String {
    pty.write("\x1b").unwrap();
    pty.read_for(Duration::from_millis(150));
    pty.write("\r").unwrap();
    strip_ansi(&pty.read_for(Duration::from_millis(350)))
}

#[test]
fn the_tui_starts_in_raw_mode_and_renders_the_shell() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new("start");
    let mut pty = fixture.spawn();
    let onboarding_output = strip_ansi(&pty.read_for(Duration::from_millis(800)));
    assert!(
        onboarding_output.contains("lh") && onboarding_output.contains("setup"),
        "full-page setup renders: {onboarding_output:?}"
    );
    assert!(
        onboarding_output.contains("Connect a provider") && onboarding_output.contains("Next"),
        "setup step and explicit nav button render: {onboarding_output:?}"
    );
    assert!(
        !onboarding_output.contains("ask anything"),
        "full-page setup hides background workspace composer: {onboarding_output:?}"
    );
    pty.write("\t").unwrap();
    pty.read_for(Duration::from_millis(150));
    let output = dismiss_setup(&mut pty);
    assert!(
        output.contains("›") && (output.contains("/model") || output.contains("/setup")),
        "workspace renders after dismissing setup: {output:?}"
    );
    assert!(
        !output.contains("f1 help"),
        "status bar omits f1 help: {output:?}"
    );
    for name in [
        "openrouter",
        "openai",
        "anthropic",
        "gemini",
        "web_fetch",
        "web_search",
        "claude",
        "codex",
        "agy",
    ] {
        assert!(
            fixture
                .home
                .join(format!(".local/share/lh/extensions/{name}/extension.toml"))
                .is_file(),
            "first-run TUI auto-installs official extension {name}"
        );
    }
    assert!(
        fixture
            .home
            .join(".local/share/lh/.official-extensions-seeded")
            .is_file()
    );
}

#[test]
fn slash_help_opens_the_help_view_and_esc_closes_it() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new("help");
    let mut pty = fixture.spawn();
    pty.read_for(Duration::from_millis(500));
    dismiss_setup(&mut pty);
    pty.write("/help\r").unwrap();
    let output = visible(&pty.read_for(Duration::from_millis(500)));
    assert!(output.contains("COMMANDS"), "help shows commands: {output:?}");
    assert!(
        output.contains("/login(/connect)"),
        "help shows login alias: {output:?}"
    );
    assert!(
        output.contains("/effort(/thinking)"),
        "help shows effort alias: {output:?}"
    );
    assert!(
        output.contains("/resume(/session)"),
        "help shows resume alias: {output:?}"
    );
    assert!(output.contains("/setup"), "help shows setup command: {output:?}");
    pty.write("\x1b[6~").unwrap();
    let scrolled = visible(&pty.read_for(Duration::from_millis(300)));
    assert!(
        scrolled.contains("KEYBINDINGS"),
        "help scrolls to keybindings: {scrolled:?}"
    );
    pty.write("\x1b").unwrap();
    pty.read_for(Duration::from_millis(200));
    pty.write("z").unwrap();
    let output = visible(&pty.read_for(Duration::from_millis(300)));
    assert!(output.contains('z'), "composer accepts input after Esc: {output:?}");
}

#[test]
fn double_esc_on_empty_composer_and_cli_resume_work() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new("resume-esc");
    let mut pty = Pty::spawn(
        binary(),
        &["resume", "--last"],
        &[("HOME", fixture.home.to_str().unwrap()), ("TERM", "xterm-256color")],
        &fixture.root,
    )
    .unwrap();
    let output = strip_ansi(&pty.read_for(Duration::from_millis(800)));
    assert!(
        output.contains("no previous sessions to resume"),
        "lh resume --last reports empty workspace: {output:?}"
    );
    pty.write("abc\x1b").unwrap();
    pty.read_for(Duration::from_millis(150));
    pty.write("\x1b").unwrap();
    pty.read_for(Duration::from_millis(80));
    pty.write("\x1b").unwrap();
    pty.read_for(Duration::from_millis(250));
    pty.write("\x1b").unwrap();
    pty.read_for(Duration::from_millis(150));
    pty.write("q").unwrap();
    let after = visible(&pty.read_for(Duration::from_millis(300)));
    assert!(
        after.contains('q'),
        "composer remains responsive after double-Esc tree: {after:?}"
    );
}

#[test]
fn typing_reaches_the_composer() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new("typing");
    let mut pty = fixture.spawn();
    pty.read_for(Duration::from_millis(500));
    dismiss_setup(&mut pty);
    pty.write("hello world").unwrap();
    let output = visible(&pty.read_for(Duration::from_millis(400)));
    assert!(output.contains("helloworld"), "typed text echoes: {output:?}");
}

#[test]
fn ctrl_o_toggles_brief_mode_and_slash_model_opens_fuzzy_picker() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new("brief-model");
    let mut pty = fixture.spawn();
    pty.read_for(Duration::from_millis(600));
    dismiss_setup(&mut pty);
    pty.write("\x0f").unwrap();
    let brief_out = strip_ansi(&pty.read_for(Duration::from_millis(400)));
    assert!(brief_out.contains("brief"), "Ctrl+O enables brief mode: {brief_out:?}");
    pty.write("\x0f").unwrap();
    pty.read_for(Duration::from_millis(250));
    pty.write("/model\r").unwrap();
    let model_out = strip_ansi(&pty.read_for(Duration::from_millis(500)));
    assert!(
        model_out.contains("model") || model_out.contains("project"),
        "/model opens dock picker: {model_out:?}"
    );
    pty.write("sonnet").unwrap();
    pty.read_for(Duration::from_millis(200));
    pty.write("\x1b").unwrap();
    pty.read_for(Duration::from_millis(200));
    pty.write("ok").unwrap();
    let after = visible(&pty.read_for(Duration::from_millis(300)));
    assert!(
        after.contains("ok"),
        "composer regains focus after closing /model: {after:?}"
    );
}
