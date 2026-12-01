#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::{process::Command, sync::Mutex, time::Duration};

use common::pty::{Pty, strip_ansi};
use unicode_width::UnicodeWidthStr;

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

    fn install_no_auth_provider_with_model_count(&self, model_count: usize) {
        let ext_src = self.root.parent().unwrap().join("mock-pty-ext");
        std::fs::create_dir_all(&ext_src).unwrap();
        let models = (1..=model_count)
            .map(|index| {
                format!(
                    "[[provider.models]]\nid = \"m{index}\"\ncontext_window = 32768\ninput_image = false\n"
                )
            })
            .collect::<String>();
        std::fs::write(
            ext_src.join("extension.toml"),
            format!(
                "name = \"mockpty\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n\n[provider]\nid = \"mock\"\nbase_url = \"http://127.0.0.1:9\"\nformat = \"chat-completions\"\n[provider.auth]\nkind = \"none\"\n{models}"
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
            "claude",
            "codex",
            "agy",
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
    wait_for(pty, "Quit setup?");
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
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    while std::time::Instant::now() < deadline {
        pty.read_for(Duration::from_millis(30));
        let screen = pty.screen_text();
        if predicate(&screen) {
            return screen;
        }
    }
    let screen = pty.screen_text();
    panic!("timed out waiting for {description}; visible screen: {screen:?}");
}

#[test]
fn the_tui_starts_in_raw_mode_and_renders_the_shell() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new("start");
    let mut pty = fixture.spawn();
    let onboarding_output = wait_for(&mut pty, "Connect a provider");
    assert!(
        onboarding_output.contains("lh") && onboarding_output.contains("setup"),
        "full-page setup renders: {onboarding_output:?}"
    );
    assert!(
        onboarding_output.contains("Step 1 of 6") || onboarding_output.contains("1 Provider") || onboarding_output.contains("1 · 2 · 3"),
        "setup renders localized first-step progress: {onboarding_output:?}"
    );
    assert!(
        (onboarding_output.contains("[ Next") && onboarding_output.contains("]")),
        "setup renders framed nav control: {onboarding_output:?}"
    );
    assert!(
        !onboarding_output.contains("Quick Start"),
        "full-page setup hides background workspace composer: {onboarding_output:?}"
    );
    pty.write("\t").unwrap();
    pty.read_for(Duration::from_millis(120));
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
fn setup_traverses_six_pages_with_seeded_no_auth_provider() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new("setup-traversal");
    fixture.configured_mock();
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");
    pty.write("/setup\r").unwrap();
    let provider = wait_for(&mut pty, "Connect a provider");
    assert!(
        provider.contains("Step 1 of 6") || provider.contains("1 Provider") || provider.contains("1 · 2 · 3"),
        "provider step renders progress: {provider:?}"
    );
    assert!((provider.contains("[ Next") && provider.contains("]")), "provider nav is framed: {provider:?}");

    pty.write("\t\r").unwrap();
    let model = wait_for(&mut pty, "m1");
    assert!(model.contains("Choose your primary model"), "model step title renders: {model:?}");

    pty.write("\t\x1b[D\r").unwrap();
    let provider_again = wait_for(&mut pty, "Connect a provider");
    assert!(
        provider_again.contains("Sign in to an installed provider"),
        "Back returns to provider step: {provider_again:?}"
    );

    pty.write("\t\x1b[C\r").unwrap();
    let model_again = wait_for(&mut pty, "m1");
    assert!(model_again.contains("Choose your primary model"), "Next returns to model step: {model_again:?}");

    pty.write("\t\r").unwrap();
    let permissions = wait_for(&mut pty, "Review permission mode");
    assert!(permissions.contains("manual"), "permission choices render: {permissions:?}");

    pty.write("\t\r").unwrap();
    let editing = wait_for(&mut pty, "Choose file editing mode");
    assert!(editing.contains("exact"), "editing choices render: {editing:?}");

    pty.write("\t\r").unwrap();
    let subagents = wait_for(&mut pty, "Configure subagents");
    assert!(subagents.contains("General subagent"), "subagent choices render: {subagents:?}");

    pty.write("\t\r").unwrap();
    let extensions = wait_for(&mut pty, "Installed extensions");
    assert!(extensions.contains("Finish"), "final step renders Finish: {extensions:?}");

    pty.write("\t\r").unwrap();
    let workspace = wait_for(&mut pty, "Quick Start");
    assert!(workspace.contains("/model"), "Finish returns to workspace: {workspace:?}");
}


#[test]
fn custom_provider_form_creates_extension_from_single_dialog() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new("custom-provider-form");
    fixture.configured_mock();
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");

    pty.write("/connect\r").unwrap();
    wait_for(&mut pty, "Add custom provider");
    pty.write("\x1b[B").unwrap();
    pty.write("\r").unwrap();
    let form = wait_for(&mut pty, "Create Custom Provider");
    assert!(form.contains("Name") || form.contains("Provider ID"), "custom provider form shows fields: {form:?}");
    assert!(form.contains("(optional)"), "optional fields are labeled: {form:?}");
    assert!(form.contains("Create & Reload"), "form footer shows create action: {form:?}");

    pty.write("customx\r").unwrap();
    pty.read_for(Duration::from_millis(80));
    pty.write("\r").unwrap();
    pty.read_for(Duration::from_millis(50));
    pty.write("https://example.com/v1\r").unwrap();
    pty.read_for(Duration::from_millis(80));
    pty.write("\r\r\r\r\r").unwrap();

    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    let manifest = fixture
        .home
        .join(".local/share/lh/extensions/customx/extension.toml");
    while !manifest.is_file() {
        assert!(
            std::time::Instant::now() < deadline,
            "custom provider manifest is created; screen: {}",
            pty.screen_text()
        );
        pty.read_for(Duration::from_millis(40));
    }
    let manifest_text = std::fs::read_to_string(manifest).unwrap();
    assert!(manifest_text.contains("id = \"customx\""), "manifest uses provider id: {manifest_text}");
    assert!(manifest_text.contains("base_url = \"https://example.com/v1\""), "manifest uses base URL: {manifest_text}");
    assert!(manifest_text.contains("format = \"chat-completions\""), "manifest uses default wire format: {manifest_text}");
}

#[test]
fn slash_help_opens_the_help_view_and_esc_closes_it() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new("help");
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Connect a provider");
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
fn export_writes_markdown_transcript_file() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new("export-markdown");
    fixture.configured_mock();
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");

    pty.write("hello export\r").unwrap();
    pty.read_for(Duration::from_millis(300));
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
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new("typing");
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Connect a provider");
    dismiss_setup(&mut pty);
    pty.write("hello world").unwrap();
    let output = wait_for_visible(&mut pty, "hello");
    assert!(output.contains("helloworld"), "typed text echoes: {output:?}");
}

#[test]
fn ctrl_o_toggles_brief_mode_and_slash_model_opens_fuzzy_picker() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new("brief-model");
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Connect a provider");
    dismiss_setup(&mut pty);
    pty.write("\x0f").unwrap();
    let brief_out = wait_for(&mut pty, "brief");
    assert!(brief_out.contains("brief"), "Ctrl+O enables brief mode: {brief_out:?}");
    pty.write("\x0f").unwrap();
    pty.read_for(Duration::from_millis(200));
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
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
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

    pty.write("\r").unwrap();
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
fn skills_catalog_prefill_completion_and_file_completion_work() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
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
fn model_list_mouse_scroll_keeps_selection_until_row_is_clicked() {
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new("model-mouse-scroll");
    fixture.configured_mock_with_model_count(30);
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");

    pty.write("/setup\r").unwrap();
    wait_for(&mut pty, "Connect a provider");
    pty.write("\t\r").unwrap();
    let setup_model = wait_for(&mut pty, "showing 1-");
    assert!(setup_model.contains("Choose your primary model"), "setup model page renders its catalog: {setup_model:?}");
    let setup_m1 = line_containing(&setup_model, "m1").unwrap_or_else(|| panic!("setup m1 row visible: {setup_model:?}"));
    assert!(setup_m1.contains('▶'), "setup m1 initially holds the selection gutter: {setup_model:?}");
    let (setup_m1_x, setup_m1_y) = text_position(&setup_model, "m1").unwrap();
    mouse_wheel_down(&mut pty, setup_m1_x, setup_m1_y);
    let setup_scrolled = wait_for(&mut pty, "showing 4-");
    assert!(!line_containing(&setup_scrolled, "m4").is_some_and(|line| line.contains('▶')), "setup model wheel scroll does not move selection to m4: {setup_scrolled:?}");
    pty.write("\x1b").unwrap();
    let setup_closed = wait_for(&mut pty, "Quick Start");
    assert!(!setup_closed.contains("Choose your primary model"), "Esc leaves setup before the dock check: {setup_closed:?}");

    pty.write("/model\r").unwrap();
    let initial = wait_for(&mut pty, "showing 1-");
    let initial_m1 = line_containing(&initial, "m1").unwrap_or_else(|| panic!("m1 row visible: {initial:?}"));
    assert!(initial_m1.contains('▶'), "m1 initially holds the selection gutter: {initial:?}");
    assert!(initial_m1.contains('✓'), "m1 initially holds the active marker: {initial:?}");
    assert!(status_line(&initial).contains("m1"), "boot status line shows m1: {initial:?}");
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
