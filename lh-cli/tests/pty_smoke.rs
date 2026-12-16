#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::{process::Command, time::Duration};

use common::pty::{Pty, strip_ansi};
use unicode_width::UnicodeWidthStr;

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
        self.spawn_sized(80, 24)
    }

    fn spawn_sized(&self, cols: u16, rows: u16) -> Pty {
        Pty::spawn_sized(
            binary(),
            &[],
            &[("HOME", self.home.to_str().unwrap()), ("TERM", "xterm-256color")],
            &self.root,
            cols,
            rows,
        )
        .unwrap()
    }

    fn install_no_auth_provider_with_model_count_and_url_thinking(
        &self,
        model_count: usize,
        base_url: &str,
        thinking: bool,
    ) {
        let ext_src = self.root.parent().unwrap().join("mock-pty-ext");
        std::fs::create_dir_all(&ext_src).unwrap();
        let thinking_lines = if thinking {
            "thinking_levels = [\"low\", \"medium\", \"high\"]\nthinking_style = \"effort\"\n"
        } else {
            ""
        };
        let models = (1..=model_count)
            .map(|index| {
                format!(
                    "[[provider.models]]\nid = \"m{index}\"\ncontext_window = 32768\ninput_image = false\n{thinking_lines}"
                )
            })
            .collect::<String>();
        std::fs::write(
            ext_src.join("extension.toml"),
            format!(
                "name = \"mockpty\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n\n[provider]\nid = \"mock\"\nbase_url = \"{base_url}\"\nformat = \"chat-completions\"\n[provider.auth]\nkind = \"none\"\n{models}"
            ),
        )
        .unwrap();
        std::fs::write(ext_src.join("main.lua"), "").unwrap();
        let install_out = Command::new(binary())
            .args(["install", ext_src.to_str().unwrap()])
            .current_dir(&self.root)
            .env("HOME", &self.home)
            .output()
            .unwrap();
        assert!(
            install_out.status.success(),
            "install no-auth provider failed: {}",
            String::from_utf8_lossy(&install_out.stderr)
        );
    }

    fn install_no_auth_provider_with_model_count_and_url(&self, model_count: usize, base_url: &str) {
        self.install_no_auth_provider_with_model_count_and_url_thinking(model_count, base_url, false);
    }

    fn install_no_auth_provider_with_model_count(&self, model_count: usize) {
        self.install_no_auth_provider_with_model_count_and_url(model_count, "http://127.0.0.1:9");
    }

    fn configure_mock_model(&self) {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            lh_core::ensure_state_tree(&self.root).unwrap();
            let project = lh_core::bootstrap::open_project_database(&self.root);
            let user = lh_core::bootstrap::open_user_database(&self.home);
            let mut writer = lh_core::bootstrap::open_configuration_writer(project, user, Vec::new())
                .await
                .unwrap();
            writer
                .set(
                    "model",
                    "mock/m1",
                    lh_core::WriteScope::Project,
                    lh_core::TimestampMs(1),
                )
                .await
                .unwrap();
        });
    }

    fn suppress_official_extensions(&self) {
        let data_dir = self.home.join(".local/share/lh");
        std::fs::create_dir_all(&data_dir).unwrap();
        let names = [
            "openrouter",
            "openai",
            "anthropic",
            "gemini",
            "web_fetch",
            "web_search",
        ];
        let entries = names
            .iter()
            .map(|name| format!("\"{name}\":{{\"version\":\"test\",\"content_hash\":null}}"))
            .collect::<Vec<_>>()
            .join(",");
        std::fs::write(
            data_dir.join(".official-extensions-seeded"),
            format!("{{\"extensions\":{{{entries}}}}}\n"),
        )
        .unwrap();
    }

    fn configured_mock_with_model_count(&self, model_count: usize) {
        self.suppress_official_extensions();
        self.install_no_auth_provider_with_model_count(model_count);
        self.configure_mock_model();
    }

    fn configured_mock(&self) {
        self.configured_mock_with_model_count(1);
    }

    fn configured_thinking_mock(&self) {
        self.suppress_official_extensions();
        self.install_no_auth_provider_with_model_count_and_url_thinking(
            1,
            "http://127.0.0.1:9",
            true,
        );
        self.configure_mock_model();
    }

    fn project_config_value(&self, key: &str) -> Option<String> {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            lh_core::ensure_state_tree(&self.root).unwrap();
            let project = lh_core::bootstrap::open_project_database(&self.root);
            let user = lh_core::bootstrap::open_user_database(&self.home);
            let writer = lh_core::bootstrap::open_configuration_writer(project, user, Vec::new())
                .await
                .unwrap();
            writer
                .configuration()
                .resolved_text(key)
                .map(str::to_owned)
        })
    }

    fn configured_mock_server(&self, base_url: &str) {
        self.suppress_official_extensions();
        self.install_no_auth_provider_with_model_count_and_url(1, base_url);
        self.configure_mock_model();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(base) = self.root.parent() {
            let _ = std::fs::remove_dir_all(base);
        }
    }
}

fn wait_for(pty: &mut Pty, needle: &str) -> String {
    pty.read_until(needle, Duration::from_secs(4))
        .unwrap_or_else(|error| panic!("{error}"));
    let _ = pty.read_for(Duration::from_millis(80));
    pty.screen_text()
}

fn wait_for_visible(pty: &mut Pty, needle: &str) -> String {
    visible(&wait_for(pty, needle))
}

fn dismiss_setup(pty: &mut Pty) -> String {
    pty.write("\x1b").unwrap();
    let confirm = wait_for(pty, "Quit setup?");
    assert!(confirm.contains("[ Stay in setup ]"), "quit confirmation offers stay action: {confirm:?}");
    assert!(confirm.contains("[ Exit anyway ]"), "quit confirmation offers exit action: {confirm:?}");
    pty.write("\r").unwrap();
    wait_for(pty, "/model")
}

fn clear_composer(pty: &mut Pty) {
    pty.write("\x15").unwrap();
    pty.read_for(Duration::from_millis(120));
}

fn text_position(screen: &str, needle: &str) -> Option<(usize, usize)> {
    screen.lines().enumerate().find_map(|(row, line)| {
        line.find(needle)
            .map(|byte| (UnicodeWidthStr::width(&line[..byte]) + 1, row + 1))
    })
}

fn line_containing<'a>(screen: &'a str, needle: &str) -> Option<&'a str> {
    screen.lines().find(|line| line.contains(needle))
}

fn mouse_click(pty: &mut Pty, x: usize, y: usize) {
    pty.write(&format!("\x1b[<0;{x};{y}M")).unwrap();
    pty.write(&format!("\x1b[<0;{x};{y}m")).unwrap();
}

fn mouse_wheel_up(pty: &mut Pty, x: usize, y: usize) {
    pty.write(&format!("\x1b[<64;{x};{y}M")).unwrap();
}

fn mouse_wheel_down(pty: &mut Pty, x: usize, y: usize) {
    pty.write(&format!("\x1b[<65;{x};{y}M")).unwrap();
}

fn thumb_position(screen: &str) -> Option<(usize, usize)> {
    screen.lines().enumerate().find_map(|(row, line)| {
        let positions = line
            .chars()
            .enumerate()
            .filter_map(|(column, character)| (character == '┃' && column > 1).then_some(column))
            .collect::<Vec<_>>();
        positions
            .windows(2)
            .find(|pair| pair[1] == pair[0] + 1)
            .map(|pair| (pair[0] + 1, row + 1))
    })
}

fn mouse_drag(pty: &mut Pty, from_x: usize, from_y: usize, to_x: usize, to_y: usize) {
    pty.write(&format!("\x1b[<0;{from_x};{from_y}M")).unwrap();
    pty.write(&format!("\x1b[<32;{to_x};{to_y}M")).unwrap();
    pty.write(&format!("\x1b[<0;{to_x};{to_y}m")).unwrap();
}

fn status_line(screen: &str) -> &str {
    screen
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
}

fn wait_for_screen(
    pty: &mut Pty,
    predicate: impl Fn(&str) -> bool,
    description: &str,
) -> String {
    pty.wait_for_screen(predicate, description, Duration::from_secs(4))
        .unwrap_or_else(|error| panic!("{error}"));
    pty.screen_text()
}

#[test]
fn the_tui_starts_in_raw_mode_and_renders_the_shell() {
    let fixture = Fixture::new("start");
    let mut pty = fixture.spawn();
    let onboarding_output = wait_for(&mut pty, "Setup Checklist");
    assert!(
        onboarding_output.contains("lh") && onboarding_output.contains("setup"),
        "full-page setup renders: {onboarding_output:?}"
    );
    assert!(
        onboarding_output.contains("Setup Checklist") && onboarding_output.contains("1. Provider"),
        "setup renders the checklist hub: {onboarding_output:?}"
    );
    assert!(
        onboarding_output.contains("Start chatting"),
        "setup renders the start action: {onboarding_output:?}"
    );
    assert!(
        !onboarding_output.contains("Quick Start"),
        "full-page setup hides background workspace composer: {onboarding_output:?}"
    );
    pty.write("\t").unwrap();
    let model_step = wait_for(&mut pty, "Choose your primary model");
    assert!(
        model_step.contains("tab steps"),
        "setup model step advertises Tab step switching: {model_step:?}"
    );
    pty.write("\x1b[Z").unwrap();
    let provider_step = wait_for(&mut pty, "Connect a provider");
    assert!(
        provider_step.contains("tab steps"),
        "Shift+Tab returns to the provider step: {provider_step:?}"
    );
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Setup Checklist");
    let output = dismiss_setup(&mut pty);
    assert!(
        output.contains("▶") && (output.contains("/model") || output.contains("/setup")),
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
fn setup_traverses_six_pages_with_seeded_no_auth_provider() {
    let fixture = Fixture::new("setup-traversal");
    fixture.configured_mock();
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");
    pty.write("/setup\r").unwrap();
    let hub = wait_for(&mut pty, "Setup Checklist");
    assert!(hub.contains("mock (connected)"), "hub shows provider status: {hub:?}");
    assert!(hub.contains("mock/m1"), "hub shows model status: {hub:?}");
    assert!(hub.contains("Start chatting"), "hub shows start action: {hub:?}");

    pty.write("\r").unwrap();
    let provider = wait_for(&mut pty, "Connect a provider");
    assert!(provider.contains("Sign in to an installed provider"), "Enter opens provider sub-page: {provider:?}");
    assert!(provider.contains("ctrl+s"), "provider sub-page shows scope action: {provider:?}");
    assert!(!provider.contains("tab buttons"), "provider sub-page no longer uses nav-button hints: {provider:?}");
    pty.write("\x1b").unwrap();
    let hub = wait_for(&mut pty, "Setup Checklist");
    assert!(hub.contains("1. Provider"), "Esc returns to checklist hub: {hub:?}");

    pty.write("\x1b[B\r").unwrap();
    wait_for(&mut pty, "Choose your primary model");
    let model = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Choose your primary model") && screen.contains("m1"),
        "model sub-page catalog",
    );
    assert!(model.contains("m1"), "model sub-page renders catalog: {model:?}");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Setup Checklist");

    pty.write("\x1b[B\r").unwrap();
    let permissions = wait_for(&mut pty, "Review permission mode");
    assert!(permissions.contains("manual"), "permission choices render: {permissions:?}");
    assert!(permissions.contains("tab steps"), "permission step advertises Tab step switching: {permissions:?}");
    pty.write("\x1b[B").unwrap();
    pty.write("\x1b").unwrap();
    let cancelled = wait_for(&mut pty, "Setup Checklist");
    assert!(!cancelled.contains("Saved: permission mode updated"), "Esc cancels the permission selection without saving: {cancelled:?}");
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Review permission mode");
    pty.write("\r").unwrap();
    let hub = wait_for(&mut pty, "Saved: permission mode updated");
    assert!(hub.contains("Setup Checklist"), "saving permissions returns to hub: {hub:?}");

    pty.write("\x1b[B\r").unwrap();
    let editing = wait_for(&mut pty, "Choose file editing mode");
    assert!(editing.contains("exact"), "editing choices render: {editing:?}");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Setup Checklist");

    pty.write("\x1b[B\r").unwrap();
    let subagents = wait_for(&mut pty, "Configure subagents");
    assert!(subagents.contains("General subagent"), "subagent choices render: {subagents:?}");
    assert!(!subagents.contains("external ACP"), "subagent page omits external-agent creation: {subagents:?}");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Setup Checklist");

    pty.write("\x1b[B\r").unwrap();
    let extensions = wait_for(&mut pty, "Add your own extension");
    assert!(extensions.contains("Custom LLM Provider"), "extension menu offers custom providers: {extensions:?}");
    assert!(extensions.contains("Starter Lua Extension"), "extension menu offers starter scaffolds: {extensions:?}");
    assert!(extensions.contains("Install existing extension"), "extension menu offers installs: {extensions:?}");
    assert!(extensions.contains("Build with lh"), "extension menu offers AI authoring: {extensions:?}");
    pty.write("\t").unwrap();
    pty.read_for(Duration::from_millis(120));
    let after_tab = pty.screen_text();
    assert!(
        line_containing(&after_tab, "Custom LLM Provider").is_some_and(|line| line.contains('▶')),
        "Tab does not move extension menu rows: {after_tab:?}"
    );
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Setup Checklist");
}


#[test]
fn setup_extension_hub_creates_starter_lua_extension_from_form() {
    let fixture = Fixture::new("starter-form");
    fixture.configured_mock();
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "ask anything");
    pty.write("/setup\r").unwrap();
    wait_for(&mut pty, "Setup Checklist");
    for _ in 0..5 {
        pty.write("\x1b[B").unwrap();
    }
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Add your own extension");
    pty.write("\x1b[B").unwrap();
    pty.write("\r").unwrap();
    let form = wait_for(&mut pty, "Create Starter Lua Extension");
    assert!(form.contains("↑↓"), "form advertises vertical field movement: {form:?}");
    assert!(!form.contains("ctrl+enter"), "form does not advertise Ctrl+Enter: {form:?}");
    pty.write("pty_tool").unwrap();
    for _ in 0..6 {
        pty.write("\t").unwrap();
    }
    pty.write("\r").unwrap();
    let screen = wait_for(&mut pty, "extension pty_tool ready");
    assert!(screen.contains("Add your own extension"), "successful creation returns to the extension menu: {screen:?}");
    let manifest = fixture.home.join(".local/share/lh/extensions/pty_tool/extension.toml");
    assert!(manifest.is_file(), "starter manifest exists at {manifest:?}");
    let text = std::fs::read_to_string(manifest).unwrap();
    assert!(text.contains("name = \"pty_tool\""));
    assert!(fixture.home.join(".local/share/lh/extensions/pty_tool/main.lua").is_file());
}

#[test]
fn slash_help_opens_the_help_view_and_esc_closes_it() {
    let fixture = Fixture::new("help");
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Setup Checklist");
    dismiss_setup(&mut pty);
    pty.write("/help\r").unwrap();
    let output = visible(&wait_for_screen(
        &mut pty,
        |screen| visible(screen).contains("/login(/connect)"),
        "help view to show login alias",
    ));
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
    assert!(output.contains("/skills"), "help shows skills command: {output:?}");
    assert!(
        output.contains("Clickanycommandtoprefillthecomposer"),
        "help explains click-to-prefill at the top: {output:?}"
    );
    pty.write("\x1b[6~").unwrap();
    pty.write("\x1b[6~").unwrap();
    let scrolled = wait_for_visible(&mut pty, "keybindings");
    assert!(
        scrolled.contains("keybindings"),
        "help scrolls to keybindings: {scrolled:?}"
    );
    pty.write("\x1b").unwrap();
    pty.read_for(Duration::from_millis(180));
    pty.write("z").unwrap();
    let output = wait_for_visible(&mut pty, "z");
    assert!(output.contains('z'), "composer accepts input after Esc: {output:?}");
}


#[test]
fn research_warns_when_no_web_tools_are_installed() {
    let fixture = Fixture::new("research-no-web-tools");
    fixture.configured_mock();
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");
    pty.write("/research\r").unwrap();
    let screen = wait_for_screen(
        &mut pty,
        |screen| visible(screen).contains("Noweb_searchorweb_fetchextension"),
        "research warning about missing web tools",
    );
    assert!(
        screen.contains("install or enable"),
        "research warning explains the next step: {screen:?}"
    );
}

#[test]
fn btw_enter_does_not_close_the_answer_overlay() {
    let fixture = Fixture::new("btw-enter");
    fixture.configured_mock();
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");
    pty.write("/btw hello\r").unwrap();
    let overlay = wait_for(&mut pty, "Answer ·");
    assert!(overlay.contains("Answer ·"), "btw answer overlay opens: {overlay:?}");
    pty.write("\r").unwrap();
    pty.read_for(Duration::from_millis(300));
    let still_open = pty.screen_text();
    assert!(still_open.contains("Answer ·"), "enter does not close btw: {still_open:?}");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Quick Start");
}

#[test]
fn resume_rows_show_relative_time_message_count_and_open_badge() {
    let fixture = Fixture::new("resume-metadata");
    fixture.configured_mock();
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");
    pty.write("hello resume\r").unwrap();
    pty.read_for(Duration::from_millis(500));
    pty.write("\x1b").unwrap();
    pty.read_for(Duration::from_millis(250));
    clear_composer(&mut pty);
    pty.write("/resume\r").unwrap();
    let screen = wait_for_screen(
        &mut pty,
        |screen| visible(screen).contains("msgs") && visible(screen).contains("open"),
        "resume row metadata and open badge",
    );
    let compact = visible(&screen);
    assert!(compact.contains("msgs"), "resume shows message counts: {screen:?}");
    assert!(compact.contains("open"), "resume marks the already-open session: {screen:?}");
    assert!(
        compact.contains("now") || compact.contains("mago") || compact.contains("hago"),
        "resume shows a relative age: {screen:?}"
    );
}


#[test]
fn login_no_auth_provider_shows_ready_next_step() {
    let fixture = Fixture::new("login-no-auth");
    fixture.configured_mock();
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");
    pty.write("/login\r").unwrap();
    let provider = wait_for(&mut pty, "mock");
    assert_eq!(provider.matches("● active").count(), 1, "login has one active input panel: {provider:?}");
    pty.write("\r").unwrap();
    let message = wait_for(&mut pty, "ready to use");
    assert!(
        message.contains("Choose another") && message.contains("press Esc to close"),
        "no-auth provider explains the next step: {message:?}"
    );
}

#[test]
fn export_writes_markdown_transcript_file() {
    let fixture = Fixture::new("export-markdown");
    fixture.configured_mock();
    let skill_dir = fixture.root.join(".agents/skills/export-skill");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: export-skill\ndescription: An export fixture\n---\n\nEXPORT_SKILL_EXPANDED_BODY marker.\n",
    )
    .unwrap();
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");

    pty.write("hello export\r").unwrap();
    pty.read_for(Duration::from_millis(300));
    pty.write("\x1b").unwrap();
    pty.read_for(Duration::from_millis(300));
    clear_composer(&mut pty);
    pty.write("/export-skill export arguments\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| {
            screen.contains("/export-skill export arguments")
                && screen.contains("[skill export-skill]")
        },
        "compact skill invocation in the transcript",
    );
    pty.write("\x1b").unwrap();
    pty.read_for(Duration::from_millis(300));
    clear_composer(&mut pty);
    pty.write("/export\r").unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    let exported = loop {
        let found = std::fs::read_dir(&fixture.root)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .find(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("lh-transcript-") && name.ends_with(".md"))
            });
        if let Some(path) = found {
            break path;
        }
        assert!(std::time::Instant::now() < deadline, "export creates a Markdown transcript file");
        pty.read_for(Duration::from_millis(30));
    };
    let markdown = std::fs::read_to_string(exported).expect("read exported transcript");
    assert!(markdown.starts_with("# lh transcript"), "export writes a Markdown transcript: {markdown:?}");
    assert!(markdown.contains("hello export"), "export includes the user message: {markdown:?}");
    assert!(
        markdown.contains("/export-skill export arguments"),
        "export keeps the compact skill invocation: {markdown:?}"
    );
    assert!(
        !markdown.contains("<!-- lh-skill:v1"),
        "export omits the internal skill marker: {markdown:?}"
    );
    assert!(
        !markdown.contains("EXPORT_SKILL_EXPANDED_BODY"),
        "export omits the expanded skill body: {markdown:?}"
    );
}

#[test]
fn double_esc_on_empty_composer_and_cli_resume_work() {
    let fixture = Fixture::new("resume-esc");
    let mut pty = Pty::spawn(
        binary(),
        &["resume", "--last"],
        &[("HOME", fixture.home.to_str().unwrap()), ("TERM", "xterm-256color")],
        &fixture.root,
    )
    .unwrap();
    let output = wait_for(&mut pty, "no previous sessions to resume");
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
    let after = wait_for_visible(&mut pty, "q");
    assert!(
        after.contains('q'),
        "composer remains responsive after double-Esc tree: {after:?}"
    );
}

#[test]
fn typing_reaches_the_composer() {
    let fixture = Fixture::new("typing");
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Setup Checklist");
    dismiss_setup(&mut pty);
    pty.write("hello world").unwrap();
    let output = wait_for_visible(&mut pty, "hello");
    assert!(output.contains("helloworld"), "typed text echoes: {output:?}");
    pty.write("\x15").unwrap();
    pty.write("/").unwrap();
    let menu = wait_for(&mut pty, "tab complete");
    assert!(menu.contains("search and select the session model"), "command menu shows descriptions: {menu:?}");
    assert!(menu.contains("enter run"), "command menu shows action hints: {menu:?}");
}

#[test]
fn ctrl_o_toggles_brief_mode_and_slash_model_opens_fuzzy_picker() {
    let fixture = Fixture::new("brief-model");
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Setup Checklist");
    let initial = dismiss_setup(&mut pty);
    assert!(
        status_line(&initial).contains("brief"),
        "TUI defaults to brief mode: {initial:?}"
    );
    pty.write("\x0f").unwrap();
    let full_out = wait_for(&mut pty, "full mode");
    assert!(
        !status_line(&full_out).contains("brief"),
        "Ctrl+O switches from default brief mode to full mode: {full_out:?}"
    );
    pty.write("\x0f").unwrap();
    let brief_out = wait_for_screen(
        &mut pty,
        |screen| status_line(screen).contains("brief"),
        "Ctrl+O to restore brief mode",
    );
    assert!(
        status_line(&brief_out).contains("brief"),
        "second Ctrl+O restores brief mode: {brief_out:?}"
    );
    pty.write("/model\r").unwrap();
    let model_out = wait_for_screen(
        &mut pty,
        |screen| screen.contains("type to filter"),
        "/model to open fuzzy picker",
    );
    assert!(
        model_out.contains("model") || model_out.contains("project"),
        "/model opens dock picker: {model_out:?}"
    );
    pty.write("sonnet").unwrap();
    pty.read_for(Duration::from_millis(160));
    pty.write("\x1b").unwrap();
    pty.read_for(Duration::from_millis(180));
    pty.write("ok").unwrap();
    let after = wait_for_visible(&mut pty, "ok");
    assert!(
        after.contains("ok"),
        "composer regains focus after closing /model: {after:?}"
    );
}

#[test]
fn config_opens_through_completion_and_routes_to_subagents() {
    let fixture = Fixture::new("config-pages");
    fixture.configured_mock();
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");
    pty.write("/conf").unwrap();
    let popup = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Commands") && screen.contains("/config"),
        "slash completion popup to show /config",
    );
    assert!(popup.contains("Commands"), "slash completion popup renders: {popup:?}");
    pty.write("\t").unwrap();
    pty.read_for(Duration::from_millis(180));
    pty.write("\r").unwrap();
    let hub = wait_for(&mut pty, "Model + effort cascade");
    assert!(hub.contains('╭'), "config panels use rounded borders: {hub:?}");
    assert!(hub.contains("Config"), "config hub is rendered: {hub:?}");
    assert!(hub.contains("tab sections"), "config advertises Tab section switching: {hub:?}");
    assert!(hub.contains("↑↓ move"), "config advertises arrow row movement: {hub:?}");

    pty.write("\t").unwrap();
    let approvals = wait_for(&mut pty, "Permission mode");
    assert!(approvals.contains("Approvals"), "Tab opens the next config section: {approvals:?}");
    pty.write("\x1b").unwrap();
    let hub = wait_for(&mut pty, "Permission mode, saved grants, trust");
    assert!(
        line_containing(&hub, "Approvals").is_some_and(|line| line.contains('▶')),
        "Esc returns to the hub with the current section selected: {hub:?}"
    );

    pty.write("\x1b[A\r").unwrap();
    let models = wait_for(&mut pty, "Model & Effort Cascade");
    assert!(models.contains("Primary"), "models page renders primary slot: {models:?}");
    assert!(!models.contains("type to filter"), "config has no filter bar: {models:?}");
    assert!(!models.contains("Connect a provider"), "models page has no connect-provider control: {models:?}");
    assert!(!models.contains("Edit apply"), "exact editing hides edit-apply slot: {models:?}");

    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Model + effort cascade");
    pty.write("\x1b[B\x1b[B\x1b[B\r").unwrap();
    let subagents = wait_for(&mut pty, "General subagent");
    let compact = visible(&subagents);
    assert!(subagents.contains("General subagent"), "subagents page renders general row: {subagents:?}");
    assert!(compact.contains("✓on"), "general subagent defaults on: {subagents:?}");
    assert!(compact.contains("Subagents"), "subagents page is rendered: {subagents:?}");
}


#[test]
fn config_split_view_tab_cycles_sections_and_arrows_switch_panes() {
    let fixture = Fixture::new("config-split");
    fixture.configured_mock();
    let mut pty = fixture.spawn_sized(120, 34);
    wait_for(&mut pty, "Quick Start");
    pty.write("/conf").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("Commands") && screen.contains("/config"),
        "slash completion popup for /config",
    );
    pty.write("\t").unwrap();
    pty.read_for(Duration::from_millis(120));
    pty.write("\r").unwrap();
    let initial = wait_for(&mut pty, "Model & Effort Cascade");
    assert_eq!(initial.matches("● active").count(), 1, "exactly one config pane is active: {initial:?}");
    assert!(initial.contains("tab sections"), "config advertises Tab sections: {initial:?}");
    assert!(initial.contains("←→ pane/value"), "split config advertises pane arrows: {initial:?}");
    assert!(!initial.contains("tab categories"), "Tab no longer means pane focus: {initial:?}");
    let (initial_active_x, _) = text_position(&initial, "● active").unwrap();
    assert!(initial_active_x > 24, "wide config opens directly in the models body pane: {initial:?}");

    pty.write("\t").unwrap();
    let approvals = wait_for(&mut pty, "Permission mode");
    assert!(approvals.contains("Approvals"), "Tab switches to the next top-level config section: {approvals:?}");
    let (tab_active_x, _) = text_position(&approvals, "● active").unwrap();
    assert!(tab_active_x > 24, "Tab preserves body focus instead of switching panes: {approvals:?}");

    pty.write("\x1b[D").unwrap();
    let rail_before_backtab = wait_for_screen(
        &mut pty,
        |screen| text_position(screen, "● active").is_some_and(|(x, _)| x < 24),
        "left arrow to focus the config rail",
    );
    assert!(rail_before_backtab.contains("Permission mode"), "Left moves to the rail without changing sections: {rail_before_backtab:?}");
    assert!(rail_before_backtab.contains("enter open"), "rail focus advertises opening the body instead of editing a body row: {rail_before_backtab:?}");

    pty.write("\x1b[Z").unwrap();
    let models = wait_for(&mut pty, "Model & Effort Cascade");
    assert!(models.contains("Primary"), "Shift+Tab switches back to the previous config section: {models:?}");
    let (backtab_active_x, _) = text_position(&models, "● active").unwrap();
    assert!(backtab_active_x < 24, "Shift+Tab preserves rail focus instead of switching panes: {models:?}");

    pty.write("\x1b[C").unwrap();
    let body_focus = wait_for_screen(
        &mut pty,
        |screen| text_position(screen, "● active").is_some_and(|(x, _)| x > 24),
        "right arrow to focus the config body",
    );
    assert!(body_focus.contains("Model & Effort Cascade"), "Right enters the body without changing sections: {body_focus:?}");
    assert!(body_focus.contains("enter change"), "body focus advertises the selected row action: {body_focus:?}");

    pty.write("\x1b[D").unwrap();
    let rail_focus = wait_for_screen(
        &mut pty,
        |screen| text_position(screen, "● active").is_some_and(|(x, _)| x < 24),
        "left arrow to focus the config rail",
    );
    assert!(rail_focus.contains("Model & Effort Cascade"), "Left returns to the rail without changing sections: {rail_focus:?}");

    for _ in 0..6 {
        pty.write("\t").unwrap();
    }
    let extension_preview = wait_for(&mut pty, "Extensions");
    assert!(extension_preview.contains("Extensions"), "repeated Tab cycles to the extensions section: {extension_preview:?}");
    pty.write("\x1b[C").unwrap();
    let extensions = wait_for(&mut pty, "Reload extensions");
    assert!(extensions.contains("Add your own extension"), "extensions page exposes creation: {extensions:?}");
    assert!(extensions.contains("↻ Reload extensions"), "extensions page exposes reload: {extensions:?}");
    assert_eq!(extensions.matches("● active").count(), 1, "extensions focus exactly one body pane: {extensions:?}");
    let (extensions_active_x, _) = text_position(&extensions, "● active").unwrap();
    assert!(extensions_active_x > 24, "Right focuses the extensions body pane: {extensions:?}");
}

#[test]
fn skills_catalog_prefill_completion_and_file_completion_work() {
    let fixture = Fixture::new("skills-completion");
    fixture.configured_mock();
    let skill_dir = fixture.root.join(".agents/skills/round-five-catalog");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: round-five-catalog\ndescription: A catalog fixture\n---\n\nSkill catalog fixture instructions.\n",
    )
    .unwrap();
    std::fs::write(fixture.root.join(".gitignore"), "tmp/\n").unwrap();
    let tmp_dir = fixture.root.join("tmp");
    std::fs::create_dir_all(&tmp_dir).unwrap();
    std::fs::write(tmp_dir.join(".round-five-ignore-target.txt"), "ignored\n").unwrap();

    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");
    pty.write("/skills\r").unwrap();
    let skills = wait_for_screen(
        &mut pty,
        |screen| screen.contains(".agents/skills/round-five-catalog/SKILL.md"),
        "skills overlay to show project skill path",
    );
    assert!(skills.contains("A catalog fixture"), "skills row shows description: {skills:?}");
    assert!(skills.contains("move"), "skills action bar explains row movement: {skills:?}");
    assert!(skills.contains(".agents/skills/round-five-catalog/SKILL.md"), "skills row shows project path: {skills:?}");

    pty.write("\r").unwrap();
    let prefilled = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Quick Start") && screen.contains("/round-five-catalog"),
        "skills prefill to return to workspace",
    );
    assert!(prefilled.contains("Quick Start"), "Enter returns to workspace instead of invoking: {prefilled:?}");
    assert!(prefilled.contains("/round-five-catalog"), "Enter prefills skill invocation: {prefilled:?}");
    assert!(!prefilled.contains("Skill catalog fixture instructions"), "prefill does not invoke skill: {prefilled:?}");

    clear_composer(&mut pty);
    pty.write("/round-five-cat").unwrap();
    let completion = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Commands") && screen.contains("/round-five-catalog"),
        "slash popup to show skill completion",
    );
    assert!(completion.contains("Commands"), "slash popup shows skill completion: {completion:?}");
    pty.write("\t").unwrap();
    let inserted = wait_for_screen(
        &mut pty,
        |screen| !screen.contains("Commands") && screen.contains("/round-five-catalog"),
        "Tab to accept skill completion and close popup",
    );
    assert!(inserted.contains("/round-five-catalog"), "Tab inserts the completed skill: {inserted:?}");
    assert!(!inserted.contains("Commands"), "slash completion popup closes after Tab: {inserted:?}");

    clear_composer(&mut pty);
    pty.write("@tmp/.round-five-ignore-tar").unwrap();
    let file_popup = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Files") && screen.contains("tmp/.round-five-ignore-target.txt"),
        "file popup to show ignored hidden file",
    );
    assert!(file_popup.contains("Files"), "hidden ignored file appears in file completion: {file_popup:?}");
    pty.write("\t").unwrap();
    pty.read_for(Duration::from_millis(250));
    pty.write("x").unwrap();
    let accepted = wait_for_screen(
        &mut pty,
        |screen| !screen.contains("Files") && screen.contains("tmp/.round-five-ignore-target.txt"),
        "Tab to accept ignored hidden file and close popup",
    );
    assert!(!accepted.contains("Files"), "file completion popup closes after Tab: {accepted:?}");
    assert!(accepted.contains("tmp/.round-five-ignore-target.txt"), "Tab accepts the ignored hidden file path: {accepted:?}");
}

#[test]
fn model_effort_slider_uses_horizontal_arrows_only() {
    let fixture = Fixture::new("model-effort-arrows");
    fixture.configured_thinking_mock();
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");
    pty.write("/model\r").unwrap();
    wait_for(&mut pty, "type to filter");
    pty.write("\r").unwrap();
    let effort = wait_for(&mut pty, "step 2 of 2");
    assert!(effort.contains("←→"), "effort stage advertises horizontal stepping: {effort:?}");
    assert!(!effort.contains("←→/↑↓"), "effort footer does not advertise vertical stepping: {effort:?}");

    pty.write("\x1b[B\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("step 2 of 2") && !screen.contains("type to filter"),
        "down-arrow effort commit to close the picker",
    );
    pty.read_for(Duration::from_millis(250));
    pty.kill();
    drop(pty);
    let after_down = fixture.project_config_value("thinking").unwrap_or_default();
    assert_eq!(after_down, "0", "Down does not step the horizontal effort slider");

    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");
    pty.write("/model\r").unwrap();
    wait_for(&mut pty, "type to filter");
    pty.write("\r").unwrap();
    wait_for(&mut pty, "step 2 of 2");
    pty.write("\x1b[C\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("step 2 of 2") && !screen.contains("type to filter"),
        "right-arrow effort commit to close the picker",
    );
    pty.read_for(Duration::from_millis(250));
    pty.kill();
    drop(pty);
    let mut after_right = String::new();
    for _ in 0..20 {
        after_right = fixture.project_config_value("thinking").unwrap_or_default();
        if after_right != "0" {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        after_right.parse::<f64>().is_ok_and(|value| value > 0.0),
        "Right steps the effort slider above off: {after_right:?}"
    );
}

#[test]
fn model_list_mouse_scroll_keeps_selection_until_row_is_clicked() {
    let fixture = Fixture::new("model-mouse-scroll");
    fixture.configured_mock_with_model_count(30);
    let mut pty = fixture.spawn();
    let startup = wait_for_screen(&mut pty, |screen| screen.contains("Quick Start") || screen.contains("Setup Checklist"), "workspace or setup");
    if startup.contains("Setup Checklist") {
        pty.write("\x1b").unwrap();
        wait_for(&mut pty, "Quick Start");
    }
    pty.write("/setup\r").unwrap();
    wait_for(&mut pty, "Setup Checklist");
    pty.write("\x1b[B\r").unwrap();
    let setup_model = wait_for(&mut pty, "showing 1-");
    assert!(setup_model.contains("Choose your primary model"), "setup model page renders its catalog: {setup_model:?}");
    let setup_m1 = line_containing(&setup_model, "m1").unwrap_or_else(|| panic!("setup m1 row visible: {setup_model:?}"));
    assert!(setup_m1.contains('▶'), "setup m1 initially holds the selection gutter: {setup_model:?}");
    let (setup_m1_x, setup_m1_y) = text_position(&setup_model, "m1").unwrap();
    mouse_wheel_down(&mut pty, setup_m1_x, setup_m1_y);
    let setup_scrolled = wait_for(&mut pty, "showing 4-");
    assert!(!line_containing(&setup_scrolled, "m4").is_some_and(|line| line.contains('▶')), "setup model wheel scroll does not move selection to m4: {setup_scrolled:?}");
    pty.write("\x1b").unwrap();
    pty.read_for(Duration::from_millis(120));
    pty.write("\x1b").unwrap();
    let setup_closed = wait_for(&mut pty, "Quick Start");
    assert!(!setup_closed.contains("Choose your primary model"), "Esc leaves setup before the dock check: {setup_closed:?}");

    pty.write("/model\r").unwrap();
    let initial = wait_for(&mut pty, "showing 1-");
    let initial_m1 = line_containing(&initial, "m1").unwrap_or_else(|| panic!("m1 row visible: {initial:?}"));
    assert!(initial_m1.contains('▶'), "m1 initially holds the selection gutter: {initial:?}");
    assert!(initial_m1.contains('✓'), "m1 initially holds the active marker: {initial:?}");
    assert!(status_line(&initial).contains("m1"), "boot status line shows m1: {initial:?}");
    assert!(initial.contains("↑↓ move"), "model picker keeps a minimal row-movement footer: {initial:?}");
    assert!(initial.contains("esc cancel"), "model footer advertises cancel: {initial:?}");
    pty.write("\t").unwrap();
    pty.read_for(Duration::from_millis(120));
    let after_tab = pty.screen_text();
    assert!(line_containing(&after_tab, "m1").is_some_and(|line| line.contains('▶')), "Tab does not move the model list selection: {after_tab:?}");
    assert!(after_tab.contains("type to filter"), "Tab leaves the model picker open: {after_tab:?}");
    let (m1_x, m1_y) = text_position(&initial, "m1").unwrap();

    mouse_wheel_down(&mut pty, m1_x, m1_y);
    let scrolled = wait_for(&mut pty, "showing 4-");
    assert!(scrolled.contains("m4"), "wheel scrolls the list range without keyboard selection movement: {scrolled:?}");
    assert!(!line_containing(&scrolled, "m4").is_some_and(|line| line.contains('▶')), "wheel alone does not move the selection gutter to m4: {scrolled:?}");

    pty.write("\r").unwrap();
    wait_for_screen(&mut pty, |screen| !screen.contains("type to filter"), "wheel-only two-step commit to close the model picker");
    pty.write("/model\r").unwrap();
    let reopened = wait_for_screen(
        &mut pty,
        |screen| {
            line_containing(screen, "m1")
                .is_some_and(|line| line.contains('▶') && line.contains('✓'))
        },
        "reopened picker to reload m1 as the selected active model",
    );
    let reopened_m1 = line_containing(&reopened, "m1").unwrap_or_else(|| panic!("m1 remains in the reopened initial range: {reopened:?}"));
    assert!(reopened_m1.contains('▶'), "reopened picker keeps the selection gutter on m1: {reopened:?}");
    assert!(reopened_m1.contains('✓'), "Enter twice after wheel-only scrolling still commits active m1: {reopened:?}");
    assert!(status_line(&reopened).contains("m1"), "reopened picker keeps status model m1: {reopened:?}");

    let (m1_x, m1_y) = text_position(&reopened, "m1").unwrap();
    mouse_wheel_down(&mut pty, m1_x, m1_y);
    let scrolled_again = wait_for(&mut pty, "showing 4-");
    let (track_x, _) = thumb_position(&scrolled_again).unwrap_or_else(|| panic!("model list scrollbar thumb visible: {scrolled_again:?}"));
    let (_, bottom_row_y) = text_position(&scrolled_again, "m5").unwrap_or_else(|| panic!("bottom visible model row present: {scrolled_again:?}"));
    mouse_click(&mut pty, track_x, bottom_row_y);
    let paged = wait_for_screen(
        &mut pty,
        |screen| screen.contains("showing 9-"),
        "track click to page the model list",
    );
    let (thumb_x, thumb_y) = thumb_position(&paged).unwrap_or_else(|| panic!("thumb remains visible after paging: {paged:?}"));
    let (_, drag_bottom_y) = text_position(&paged, "m13").unwrap_or_else(|| panic!("bottom visible row present after paging: {paged:?}"));
    mouse_drag(&mut pty, thumb_x, thumb_y, thumb_x, drag_bottom_y);
    let dragged = wait_for_screen(
        &mut pty,
        |screen| screen.contains("m29"),
        "thumb drag to reach the end of the model list",
    );
    assert!(dragged.contains("m29"), "dragging the thumb reaches the final model rows: {dragged:?}");

    let (m29_x, m29_y) = text_position(&dragged, "m29").unwrap_or_else(|| panic!("m29 visible after thumb drag: {dragged:?}"));
    mouse_click(&mut pty, m29_x, m29_y);
    let clicked = wait_for_screen(
        &mut pty,
        |screen| line_containing(screen, "m29").is_some_and(|line| line.contains('▶')),
        "click to move the selection gutter to m29",
    );
    assert!(line_containing(&clicked, "m29").is_some_and(|line| line.contains('▶')), "clicking a visible row moves the selection gutter to m29: {clicked:?}");
    pty.write("\r").unwrap();
    let committed = wait_for_screen(
        &mut pty,
        |screen| !screen.contains("type to filter") && status_line(screen).contains("m29"),
        "clicked model commit to reach the status line",
    );
    assert!(status_line(&committed).contains("m29"), "final status line shows the clicked model: {committed:?}");
}

struct MockChatServer {
    port: u16,
    shutdown: std::sync::Arc<std::sync::atomic::AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl MockChatServer {
    fn start(replies: Vec<&str>) -> Self {
        use std::{
            collections::VecDeque,
            io::{Read, Write},
            net::TcpListener,
            sync::{
                Arc, Mutex,
                atomic::{AtomicBool, Ordering},
            },
        };

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock chat server");
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let shutdown = Arc::new(AtomicBool::new(false));
        let queue = Arc::new(Mutex::new(
            replies.into_iter().map(str::to_owned).collect::<VecDeque<_>>(),
        ));
        let flag = Arc::clone(&shutdown);
        let handle = std::thread::spawn(move || {
            while !flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream.set_nonblocking(false).unwrap();
                        let queue = Arc::clone(&queue);
                        std::thread::spawn(move || {
                            let mut buf = Vec::new();
                            let mut chunk = [0u8; 4096];
                            let mut content_length = 0usize;
                            let mut header_end = None;
                            loop {
                                match stream.read(&mut chunk) {
                                    Ok(0) => break,
                                    Ok(n) => {
                                        buf.extend_from_slice(&chunk[..n]);
                                        if header_end.is_none()
                                            && let Some(pos) =
                                                buf.windows(4).position(|w| w == b"\r\n\r\n")
                                        {
                                            header_end = Some(pos + 4);
                                            let headers = String::from_utf8_lossy(&buf[..pos]);
                                            for line in headers.lines() {
                                                if let Some((name, val)) = line.split_once(':')
                                                    && name.eq_ignore_ascii_case("content-length")
                                                {
                                                    content_length = val.trim().parse().unwrap_or(0);
                                                }
                                            }
                                        }
                                        if let Some(end) = header_end
                                            && buf.len() >= end + content_length
                                        {
                                            break;
                                        }
                                    }
                                    Err(_) => return,
                                }
                            }
                            let text = queue
                                .lock()
                                .unwrap()
                                .pop_front()
                                .unwrap_or_else(|| "FALLBACK_REPLY".to_owned());
                            let sse = format!(
                                "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{text}\"}},\"finish_reason\":null}}]}}\n\ndata: {{\"choices\":[{{\"delta\":{{}},\"finish_reason\":\"stop\"}}],\"usage\":{{\"prompt_tokens\":120,\"completion_tokens\":15}}}}\n\ndata: [DONE]\n\n"
                            );
                            let response = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                                sse.len()
                            );
                            let _ = stream.write_all(response.as_bytes());
                            let _ = stream.flush();
                        });
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            port,
            shutdown,
            handle: Some(handle),
        }
    }

    fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

impl Drop for MockChatServer {
    fn drop(&mut self) {
        self.shutdown
            .store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[test]
fn tree_rewind_shrinks_rendered_transcript_clears_ctx_and_exports_active_branch() {
    let fixture = Fixture::new("tree-rewind-shrink");
    let server = MockChatServer::start(vec!["ALPHA_REPLY", "BETA_REPLY"]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_sized(100, 30);
    wait_for(&mut pty, "Quick Start");

    pty.write("FIRST_PROMPT\r").unwrap();
    let after_first = wait_for_screen(
        &mut pty,
        |screen| {
            screen.contains("ALPHA_REPLY")
                && status_line(screen).contains("ctx")
                && !status_line(screen).contains("running")
        },
        "first turn reply and ctx indicator",
    );
    assert!(after_first.contains("FIRST_PROMPT"), "first prompt rendered: {after_first:?}");

    pty.write("SECOND_PROMPT\r").unwrap();
    let after_second = wait_for_screen(
        &mut pty,
        |screen| screen.contains("BETA_REPLY") && !status_line(screen).contains("running"),
        "second turn reply",
    );
    assert!(after_second.contains("SECOND_PROMPT"), "second prompt rendered: {after_second:?}");

    pty.write("/tree\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("Conversation Tree") && screen.contains("BETA_REPLY"),
        "tree overlay listing both turns",
    );

    pty.write("\x1b[A\x1b[A").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| line_containing(screen, "ALPHA_REPLY").is_some_and(|line| line.contains('▶')),
        "selection moved to ALPHA_REPLY",
    );
    pty.write("\r").unwrap();

    let rewound = wait_for_screen(
        &mut pty,
        |screen| {
            !screen.contains("Conversation Tree")
                && screen.contains("conversation rewound")
                && screen.contains("ALPHA_REPLY")
                && !screen.contains("BETA_REPLY")
                && !screen.contains("SECOND_PROMPT")
        },
        "transcript to shrink to ALPHA_REPLY after rewind",
    );
    assert!(rewound.contains("FIRST_PROMPT"), "first prompt stays rendered: {rewound:?}");
    assert!(!status_line(&rewound).contains("ctx"), "ctx indicator cleared after rewind: {rewound:?}");
    assert!(!status_line(&rewound).contains("cache"), "cache indicator cleared after rewind: {rewound:?}");

    pty.write("/export\r").unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    let exported = loop {
        let found = std::fs::read_dir(&fixture.root)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .find(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("lh-transcript-") && name.ends_with(".md"))
            });
        if let Some(path) = found {
            break path;
        }
        assert!(std::time::Instant::now() < deadline, "export creates a Markdown transcript file");
        pty.read_for(Duration::from_millis(30));
    };
    let markdown = std::fs::read_to_string(exported).expect("read exported transcript");
    assert!(markdown.contains("FIRST_PROMPT") && markdown.contains("ALPHA_REPLY"), "export contains active branch: {markdown:?}");
    assert!(!markdown.contains("SECOND_PROMPT") && !markdown.contains("BETA_REPLY"), "export excludes rewound turns: {markdown:?}");

    pty.write("/tree\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("Conversation Tree") && screen.contains("FIRST_PROMPT"),
        "tree overlay reopened",
    );
    pty.write("\x1b[A").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| line_containing(screen, "FIRST_PROMPT").is_some_and(|line| line.contains('▶')),
        "selection moved to FIRST_PROMPT",
    );
    pty.write("\r").unwrap();

    let at_start = wait_for_screen(
        &mut pty,
        |screen| {
            !screen.contains("Conversation Tree")
                && screen.contains("rewound to the start of the conversation")
                && !screen.contains("ALPHA_REPLY")
        },
        "minimal local rewind notice when rewound before first message",
    );
    assert!(!at_start.contains("Quick Start"), "welcome screen is not shown when rewound to start: {at_start:?}");
    assert!(at_start.contains("FIRST_PROMPT"), "composer is prefilled with FIRST_PROMPT: {at_start:?}");
}

struct GatedStreamingChatServer {
    port: u16,
    shutdown: std::sync::Arc<std::sync::atomic::AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl GatedStreamingChatServer {
    fn start(
        first_chunk: String,
        second_chunk: String,
        follow_up_reply: String,
    ) -> (Self, std::sync::mpsc::Sender<()>) {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            sync::{
                Arc, Mutex,
                atomic::{AtomicBool, AtomicUsize, Ordering},
                mpsc,
            },
        };

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind gated mock chat server");
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let shutdown = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&shutdown);
        let turn = Arc::new(AtomicUsize::new(0));
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let release_rx = Arc::new(Mutex::new(Some(release_rx)));

        let handle = std::thread::spawn(move || {
            while !flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream.set_nonblocking(false).unwrap();
                        let turn_index = turn.fetch_add(1, Ordering::SeqCst);
                        let first_chunk = first_chunk.clone();
                        let second_chunk = second_chunk.clone();
                        let follow_up_reply = follow_up_reply.clone();
                        let release_rx = Arc::clone(&release_rx);
                        std::thread::spawn(move || {
                            let mut buf = Vec::new();
                            let mut chunk = [0u8; 4096];
                            let mut content_length = 0usize;
                            let mut header_end = None;
                            loop {
                                match stream.read(&mut chunk) {
                                    Ok(0) => break,
                                    Ok(n) => {
                                        buf.extend_from_slice(&chunk[..n]);
                                        if header_end.is_none()
                                            && let Some(pos) =
                                                buf.windows(4).position(|w| w == b"\r\n\r\n")
                                        {
                                            header_end = Some(pos + 4);
                                            let headers = String::from_utf8_lossy(&buf[..pos]);
                                            for line in headers.lines() {
                                                if let Some((name, val)) = line.split_once(':')
                                                    && name.eq_ignore_ascii_case("content-length")
                                                {
                                                    content_length = val.trim().parse().unwrap_or(0);
                                                }
                                            }
                                        }
                                        if let Some(end) = header_end
                                            && buf.len() >= end + content_length
                                        {
                                            break;
                                        }
                                    }
                                    Err(_) => return,
                                }
                            }
                            let headers = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n";
                            if stream.write_all(headers.as_bytes()).is_err() {
                                return;
                            }
                            let write_chunk = |stream: &mut std::net::TcpStream, body: &str| {
                                let frame = format!("{:x}\r\n{body}\r\n", body.len());
                                let _ = stream.write_all(frame.as_bytes());
                                let _ = stream.flush();
                            };
                            if turn_index == 0 {
                                let payload_one = serde_json::json!({
                                    "choices": [{
                                        "delta": { "content": first_chunk },
                                        "finish_reason": null
                                    }]
                                });
                                write_chunk(&mut stream, &format!("data: {payload_one}\n\n"));
                                if let Some(rx) = release_rx.lock().unwrap().take() {
                                    let _ = rx.recv_timeout(Duration::from_secs(5));
                                }
                                let payload_two = serde_json::json!({
                                    "choices": [{
                                        "delta": { "content": second_chunk },
                                        "finish_reason": null
                                    }]
                                });
                                write_chunk(&mut stream, &format!("data: {payload_two}\n\n"));
                            } else {
                                let payload = serde_json::json!({
                                    "choices": [{
                                        "delta": { "content": follow_up_reply },
                                        "finish_reason": null
                                    }]
                                });
                                write_chunk(&mut stream, &format!("data: {payload}\n\n"));
                            }
                            let finish = "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":40}}\n\ndata: [DONE]\n\n";
                            write_chunk(&mut stream, finish);
                            let _ = stream.write_all(b"0\r\n\r\n");
                            let _ = stream.flush();
                        });
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        (
            Self {
                port,
                shutdown,
                handle: Some(handle),
            },
            release_tx,
        )
    }

    fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

impl Drop for GatedStreamingChatServer {
    fn drop(&mut self) {
        self.shutdown
            .store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[test]
fn transcript_scroll_stays_pinned_during_streaming_and_bottom_button_jumps_back() {
    let fixture = Fixture::new("transcript-scroll-pin");
    let first_chunk = (1..=30)
        .map(|index| format!("STREAM_HEAD_{index:02}"))
        .collect::<Vec<_>>()
        .join("\n");
    let second_chunk = format!(
        "\n{}",
        (1..=15)
            .map(|index| format!("STREAM_TAIL_{index:02}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let (server, release_tx) = GatedStreamingChatServer::start(
        first_chunk,
        second_chunk,
        "FOLLOWUP_BOTTOM_MARKER".to_owned(),
    );
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_sized(100, 24);
    wait_for(&mut pty, "Quick Start");

    pty.write("START_STREAM\r").unwrap();
    let streaming = wait_for_screen(
        &mut pty,
        |screen| screen.contains("STREAM_HEAD_30") && status_line(screen).contains("running"),
        "initial streaming lines visible while turn is still running",
    );
    let (scroll_x, scroll_y) = text_position(&streaming, "STREAM_HEAD_30")
        .unwrap_or_else(|| panic!("STREAM_HEAD_30 visible: {streaming:?}"));

    for _ in 0..8 {
        mouse_wheel_up(&mut pty, scroll_x, scroll_y);
        pty.read_for(Duration::from_millis(40));
    }
    let pinned = wait_for_screen(
        &mut pty,
        |screen| screen.contains("STREAM_HEAD_05") && screen.contains("Jump to bottom"),
        "scrolled up to STREAM_HEAD_05 with Jump to bottom button visible",
    );
    let pinned_row = text_position(&pinned, "STREAM_HEAD_05")
        .unwrap_or_else(|| panic!("STREAM_HEAD_05 position: {pinned:?}"))
        .1;

    release_tx.send(()).unwrap();
    let after_stream = wait_for_screen(
        &mut pty,
        |screen| !status_line(screen).contains("running") && screen.contains("Jump to bottom"),
        "streaming turn completed while scrolled up",
    );
    let after_row = text_position(&after_stream, "STREAM_HEAD_05")
        .unwrap_or_else(|| panic!("STREAM_HEAD_05 stayed pinned after more output: {after_stream:?}"))
        .1;
    assert_eq!(
        after_row, pinned_row,
        "viewport did not auto-scroll down while streaming: before={pinned:?}, after={after_stream:?}"
    );
    assert!(
        !after_stream.contains("STREAM_TAIL_15"),
        "new tail output stayed below the pinned viewport: {after_stream:?}"
    );

    let (button_x, button_y) = text_position(&after_stream, "Jump to bottom")
        .unwrap_or_else(|| panic!("Jump to bottom button visible: {after_stream:?}"));
    mouse_click(&mut pty, button_x, button_y);
    let at_bottom = wait_for_screen(
        &mut pty,
        |screen| screen.contains("STREAM_TAIL_15") && !screen.contains("Jump to bottom"),
        "clicking Jump to bottom returns to the end of the transcript",
    );
    assert!(
        at_bottom.contains("STREAM_TAIL_15"),
        "bottom of transcript visible after clicking Jump to bottom: {at_bottom:?}"
    );

    for _ in 0..8 {
        mouse_wheel_up(&mut pty, scroll_x, scroll_y);
        pty.read_for(Duration::from_millis(40));
    }
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("Jump to bottom") && !screen.contains("STREAM_TAIL_15"),
        "scrolled up again before submitting next prompt",
    );

    pty.write("SECOND_PROMPT\r").unwrap();
    let after_submit = wait_for_screen(
        &mut pty,
        |screen| {
            screen.contains("FOLLOWUP_BOTTOM_MARKER")
                && !screen.contains("Jump to bottom")
                && !status_line(screen).contains("running")
        },
        "submitting a new prompt jumps back to bottom and follows reply",
    );
    assert!(
        after_submit.contains("FOLLOWUP_BOTTOM_MARKER"),
        "new reply is visible at bottom: {after_submit:?}"
    );
}

#[test]
fn markdown_table_wraps_long_cells_without_ellipsis_truncation() {
    let fixture = Fixture::new("markdown-table-wrap");
    let table_reply = concat!(
        "| Col | Details |\\n",
        "| --- | --- |\\n",
        "| alpha | TABLE_CELL_START this long table cell explains rendering behavior across multiple wrapped lines TABLE_CELL_END |"
    );
    let server = MockChatServer::start(vec![table_reply]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_sized(72, 24);
    wait_for(&mut pty, "Quick Start");

    pty.write("SHOW_TABLE\r").unwrap();
    let screen = wait_for_screen(
        &mut pty,
        |screen| {
            screen.contains("TABLE_CELL_START")
                && screen.contains("TABLE_CELL_END")
                && !status_line(screen).contains("running")
        },
        "wrapped markdown table showing both start and end markers",
    );
    assert!(
        screen.contains('╭') && screen.contains('╰') && screen.contains('│'),
        "markdown table keeps bordered layout: {screen:?}"
    );
    let table_lines: Vec<&str> = screen
        .lines()
        .filter(|line| line.contains('│'))
        .collect();
    assert!(
        table_lines.len() >= 3,
        "long cell wraps across multiple table rows: {table_lines:?}"
    );
    assert!(
        table_lines.iter().all(|line| !line.contains('…')),
        "table cells do not truncate with ellipsis: {table_lines:?}"
    );
}
