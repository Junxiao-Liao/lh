#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::{process::Command, time::Duration};

use common::pty::{Pty, strip_ansi};
use unicode_width::UnicodeWidthStr;

fn visible(text: &str) -> String {
    strip_ansi(text)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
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
            &[
                ("HOME", self.home.to_str().unwrap()),
                ("TERM", "xterm-256color"),
            ],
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

    fn install_no_auth_provider_with_model_count_and_url(
        &self,
        model_count: usize,
        base_url: &str,
    ) {
        self.install_no_auth_provider_with_model_count_and_url_thinking(
            model_count,
            base_url,
            false,
        );
    }

    fn install_no_auth_provider_with_model_count(&self, model_count: usize) {
        self.install_no_auth_provider_with_model_count_and_url(model_count, "http://127.0.0.1:9");
    }

    fn configure_scoped_value(&self, key: &str, value: &str, scope: lh_core::WriteScope) {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            lh_core::ensure_state_tree(&self.root).unwrap();
            let project = lh_core::bootstrap::open_project_database(&self.root);
            let user = lh_core::bootstrap::open_user_database(&self.home);
            let mut writer =
                lh_core::bootstrap::open_configuration_writer(project, user, Vec::new())
                    .await
                    .unwrap();
            writer
                .set(key, value, scope, lh_core::TimestampMs(1))
                .await
                .unwrap();
        });
    }

    fn configure_project_value(&self, key: &str, value: &str) {
        self.configure_scoped_value(key, value, lh_core::WriteScope::Project);
    }

    fn configure_mock_model(&self) {
        self.configure_project_value("model", "mock/m1");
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

    fn install_mock_web_tools(&self) {
        let ext_src = self.root.parent().unwrap().join("mock-web-ext");
        std::fs::create_dir_all(&ext_src).unwrap();
        std::fs::write(
            ext_src.join("extension.toml"),
            "name = \"mockweb\"
version = \"0.1.0\"
entry = \"main.lua\"
kinds = [\"tool\"]
",
        )
        .unwrap();
        std::fs::write(
            ext_src.join("main.lua"),
            r#"local schema = { type = "object" }
register_tool("mock_search", "Mock search", schema, function(args)
    return { scope = "web", exhaustive = false, results = {} }
end, "web_search")
register_tool("mock_fetch", "Mock fetch", schema, function(args)
    return { final_url = args.url or "", status = 200, content_type = "text/plain", complete = true, text = "" }
end, "web_fetch")
"#,
        )
        .unwrap();
        let install_out = Command::new(binary())
            .args(["install", ext_src.to_str().unwrap()])
            .current_dir(&self.root)
            .env("HOME", &self.home)
            .output()
            .unwrap();
        assert!(
            install_out.status.success(),
            "install mock web tools failed: {}",
            String::from_utf8_lossy(&install_out.stderr)
        );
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
            writer.configuration().resolved_text(key).map(str::to_owned)
        })
    }

    fn configured_mock_server(&self, base_url: &str) {
        self.suppress_official_extensions();
        self.install_no_auth_provider_with_model_count_and_url(1, base_url);
        self.configure_mock_model();
    }

    fn project_config_value_with_keys(&self, key: &str, extra_keys: &[&str]) -> Option<String> {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            lh_core::ensure_state_tree(&self.root).unwrap();
            let project = lh_core::bootstrap::open_project_database(&self.root);
            let user = lh_core::bootstrap::open_user_database(&self.home);
            let entries: Vec<lh_core::KeyEntry> = extra_keys
                .iter()
                .map(|name| {
                    lh_core::KeyEntry::dynamic(
                        (*name).to_owned(),
                        None,
                        |_| true,
                        |_| String::new(),
                    )
                })
                .collect();
            let writer = lh_core::bootstrap::open_configuration_writer(project, user, entries)
                .await
                .unwrap();
            writer.configuration().resolved_text(key).map(str::to_owned)
        })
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
    assert!(
        confirm.contains("[ Stay in setup ]"),
        "quit confirmation offers stay action: {confirm:?}"
    );
    assert!(
        confirm.contains("[ Exit anyway ]"),
        "quit confirmation offers exit action: {confirm:?}"
    );
    pty.write("\r").unwrap();
    wait_for(pty, "/model")
}

fn clear_composer(pty: &mut Pty) {
    pty.write(&"\x7f".repeat(120)).unwrap();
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

struct SessionSnapshot {
    all: Vec<lh_core::MessageEntry>,
    active: Vec<lh_core::MessageEntry>,
    metadata: lh_core::SessionMetadata,
}

fn session_ids(root: &std::path::Path) -> std::collections::BTreeSet<String> {
    let directory = root.join(".agents/sessions");
    std::fs::read_dir(directory)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            (path.extension().and_then(|extension| extension.to_str()) == Some("db"))
                .then(|| {
                    path.file_stem()
                        .and_then(|stem| stem.to_str())
                        .map(str::to_owned)
                })
                .flatten()
        })
        .collect()
}

fn only_session_id(root: &std::path::Path) -> String {
    let ids = session_ids(root);
    assert_eq!(ids.len(), 1, "session ids: {ids:?}");
    ids.into_iter().next().unwrap()
}

fn wait_for_new_session_id(
    root: &std::path::Path,
    before: &std::collections::BTreeSet<String>,
) -> String {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let now = session_ids(root);
        let mut new = now.difference(before);
        if let Some(id) = new.next() {
            assert!(new.next().is_none(), "multiple new session ids: {now:?}");
            return id.clone();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "new session database appeared; before={before:?} now={now:?}"
        );
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn try_snapshot_session(root: &std::path::Path, id: &str) -> Result<SessionSnapshot, String> {
    let root = root.to_path_buf();
    let id = id.to_owned();
    let runtime = tokio::runtime::Runtime::new().map_err(|error| error.to_string())?;
    runtime.block_on(async move {
        let session_id = lh_core::SessionId::new(id).map_err(|error| error.to_string())?;
        let view = lh_core::bootstrap::open_read_only_existing_session(&root, &session_id)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "session is missing".to_owned())?;
        let metadata = view.metadata().await.map_err(|error| error.to_string())?;
        let limit = std::num::NonZeroU16::new(500).unwrap();
        let mut all = Vec::new();
        let mut after = None;
        loop {
            let page = view
                .history_page(after, limit)
                .await
                .map_err(|error| error.to_string())?;
            if page.is_empty() {
                break;
            }
            after = page.last().map(|entry| entry.ordinal);
            all.extend(page);
        }
        let active = view
            .active_branch_entries()
            .await
            .map_err(|error| error.to_string())?;
        Ok(SessionSnapshot {
            all,
            active,
            metadata,
        })
    })
}

fn wait_for_session_snapshot(
    root: &std::path::Path,
    id: &str,
    predicate: impl Fn(&SessionSnapshot) -> bool,
    description: &str,
) -> SessionSnapshot {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let mut last: String;
    loop {
        match try_snapshot_session(root, id) {
            Ok(snapshot) if predicate(&snapshot) && consistent(&snapshot) => return snapshot,
            Ok(_) => last = "snapshot did not satisfy the predicate".to_owned(),
            Err(error) => last = error,
        }
        assert!(
            std::time::Instant::now() < deadline,
            "{description}: {last}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn turn_boundaries(entries: &[lh_core::MessageEntry]) -> usize {
    entries
        .iter()
        .filter(|entry| {
            matches!(
                lh_core::decode_entry(entry),
                lh_core::EntryPayload::TurnBoundary
            )
        })
        .count()
}

fn consistent(snapshot: &SessionSnapshot) -> bool {
    let ordinals: std::collections::BTreeSet<i64> =
        snapshot.all.iter().map(|entry| entry.ordinal.0).collect();
    snapshot
        .active
        .iter()
        .all(|entry| ordinals.contains(&entry.ordinal.0))
}

fn write_command_once_input_settles(
    pty: &mut Pty,
    command: &str,
    predicate: impl Fn(&str) -> bool,
    description: &str,
) -> String {
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    loop {
        pty.write(&format!("{command}\r")).unwrap();
        let attempt = std::time::Instant::now() + Duration::from_millis(1500);
        loop {
            let _ = pty.read_for(Duration::from_millis(60));
            let screen = pty.screen_text();
            if predicate(&screen) {
                return screen;
            }
            if std::time::Instant::now() >= attempt {
                break;
            }
        }
        assert!(std::time::Instant::now() < deadline, "{description}");
        pty.write(&"\x7f".repeat(40)).unwrap();
        let _ = pty.read_for(Duration::from_millis(60));
    }
}

fn user_texts(entries: &[lh_core::MessageEntry]) -> Vec<String> {
    entries
        .iter()
        .filter_map(|entry| match lh_core::decode_entry(entry) {
            lh_core::EntryPayload::UserMessage(text) => Some(text),
            _ => None,
        })
        .collect()
}

fn graph_signature(
    entries: &[lh_core::MessageEntry],
) -> Vec<(lh_core::EntryKind, Option<usize>, String)> {
    let positions: std::collections::HashMap<i64, usize> = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| (entry.ordinal.0, index))
        .collect();
    entries
        .iter()
        .map(|entry| {
            (
                entry.kind,
                entry
                    .parent
                    .and_then(|parent| positions.get(&parent.0).copied()),
                entry.payload.clone(),
            )
        })
        .collect()
}

fn submit_prompt(pty: &mut Pty, prompt: &str, reply: &str) {
    pty.write(&format!("{prompt}\r")).unwrap();
    wait_for_screen(
        pty,
        |screen| screen.contains(reply) && !status_line(screen).contains("running"),
        "prompt reply",
    );
}

fn rewind_to_alpha(pty: &mut Pty) {
    pty.write("/tree\r").unwrap();
    wait_for_screen(
        pty,
        |screen| screen.contains("Conversation Tree") && screen.contains("BETA_REPLY"),
        "tree overlay before rewind",
    );
    pty.write("\x1b[A\x1b[A\r").unwrap();
    wait_for_screen(
        pty,
        |screen| {
            !screen.contains("Conversation Tree")
                && screen.contains("ALPHA_REPLY")
                && !screen.contains("BETA_REPLY")
        },
        "rewind to ALPHA_REPLY",
    );
}

fn create_branching_conversation(pty: &mut Pty) {
    submit_prompt(pty, "FIRST_PROMPT", "ALPHA_REPLY");
    submit_prompt(pty, "SECOND_PROMPT", "BETA_REPLY");
    rewind_to_alpha(pty);
    submit_prompt(pty, "GAMMA_PROMPT", "GAMMA_REPLY");
}

fn wait_for_child_session_id(root: &std::path::Path) -> String {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        for id in session_ids(root) {
            if let Ok(snapshot) = try_snapshot_session(root, &id)
                && snapshot.metadata.parent.is_some()
            {
                return id;
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "child session metadata appears"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn session_grant_count(root: &std::path::Path, id: &str) -> usize {
    let root = root.to_path_buf();
    let id = id.to_owned();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async move {
        let session_id = lh_core::SessionId::new(id).unwrap();
        let database = lh_core::bootstrap::open_session(
            &root.join(".agents/sessions"),
            &session_id,
            lh_core::TimestampMs(1),
        )
        .await
        .unwrap();
        lh_core::SessionGrants::new(&database)
            .grants()
            .await
            .unwrap()
            .len()
    })
}

fn record_session_grant(root: &std::path::Path, id: &str) {
    let root = root.to_path_buf();
    let id = id.to_owned();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async move {
        let session_id = lh_core::SessionId::new(id).unwrap();
        let database = lh_core::bootstrap::open_session(
            &root.join(".agents/sessions"),
            &session_id,
            lh_core::TimestampMs(1),
        )
        .await
        .unwrap();
        lh_core::SessionGrants::new(&database)
            .record(
                &lh_core::GrantColumns::command("bash", "echo isolated", "."),
                lh_core::TimestampMs(1),
            )
            .await
            .unwrap();
    });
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

fn take_copied_text(pty: &mut Pty) -> String {
    let _ = pty.read_for(Duration::from_millis(250));
    let payloads = pty.take_osc52_payloads();
    assert!(!payloads.is_empty(), "mouse copy emits an OSC52 payload");
    let encoded = payloads.last().unwrap();
    let bytes = base64::engine::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded)
        .unwrap();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn bounded_mouse_selection_config_split_copies_only_rail() {
    let fixture = Fixture::new("bounded-config-rail");
    fixture.configured_mock();
    let mut pty = fixture.spawn_sized(120, 34);
    wait_for(&mut pty, "Quick Start");
    pty.write("/conf").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("Commands") && screen.contains("/config"),
        "slash completion popup for bounded config selection",
    );
    pty.write("\t").unwrap();
    pty.read_for(Duration::from_millis(120));
    pty.write("\r").unwrap();
    let screen = wait_for(&mut pty, "Model & Effort Cascade");
    let (models_y, models_line) = screen
        .lines()
        .enumerate()
        .find_map(|(row, line)| line.contains("▶ Models").then_some((row + 1, line)))
        .unwrap();
    let models_byte = models_line.find("Models").unwrap();
    let models_x = UnicodeWidthStr::width(&models_line[..models_byte]) + 1;
    let editing_y = screen
        .lines()
        .enumerate()
        .find_map(|(row, line)| line.contains("  Editing").then_some(row + 1))
        .unwrap();
    assert!(
        models_x < 24,
        "models rail row is in the left pane: {screen:?}"
    );

    let _ = pty.take_osc52_payloads();
    mouse_drag(&mut pty, models_x, models_y, 22, editing_y);
    let copied = take_copied_text(&mut pty);
    assert!(
        copied.contains("Models") && copied.contains("Approvals") && copied.contains("Editing"),
        "multiline rail copy includes rail entries from ({models_x}, {models_y}) to row {editing_y}: {copied:?}"
    );
    assert!(
        !copied.contains('│'),
        "rail copy excludes panel borders and the split divider: {copied:?}"
    );
    assert!(
        !copied.contains("Primary") && !copied.contains("Model & Effort Cascade"),
        "rail copy excludes the right config pane: {copied:?}"
    );

    let (primary_x, primary_y) = text_position(&screen, "Primary").unwrap();
    let _ = pty.take_osc52_payloads();
    mouse_drag(&mut pty, primary_x, primary_y, 118, primary_y + 2);
    let copied = take_copied_text(&mut pty);
    assert!(
        copied.contains("Primary"),
        "right-pane copy includes body content: {copied:?}"
    );
    assert!(
        !copied.contains('│'),
        "right-pane copy excludes body panel borders: {copied:?}"
    );
    assert!(
        !copied.contains("Approvals") && !copied.contains("Editing"),
        "right-pane copy excludes the left config rail: {copied:?}"
    );
}

#[test]
fn bounded_mouse_selection_welcome_column_excludes_neighbor_card() {
    let fixture = Fixture::new("bounded-welcome-column");
    fixture.configured_mock();
    let mut pty = fixture.spawn_sized(100, 30);
    let screen = wait_for(&mut pty, "Quick Start");
    let (model_x, model_y) = screen
        .lines()
        .enumerate()
        .find_map(|(row, line)| {
            (line.contains("/model") && line.contains("/tree")).then(|| {
                let byte = line.find("/model").unwrap();
                (UnicodeWidthStr::width(&line[..byte]) + 1, row + 1)
            })
        })
        .unwrap();

    let _ = pty.take_osc52_payloads();
    mouse_drag(&mut pty, model_x, model_y, 96, model_y + 2);
    let copied = take_copied_text(&mut pty);
    assert!(
        copied.contains("/model") && copied.contains("/config") && copied.contains("/skills"),
        "welcome column copy includes left-column commands: {copied:?}"
    );
    assert!(
        !copied.contains("/tree") && !copied.contains("/resume"),
        "welcome column copy excludes the neighboring right column: {copied:?}"
    );

    let (tree_x, tree_y) = screen
        .lines()
        .enumerate()
        .find_map(|(row, line)| {
            (line.contains("/model") && line.contains("/tree")).then(|| {
                let byte = line.find("/tree").unwrap();
                (UnicodeWidthStr::width(&line[..byte]) + 1, row + 1)
            })
        })
        .unwrap();
    let _ = pty.take_osc52_payloads();
    mouse_drag(&mut pty, tree_x, tree_y, 96, tree_y + 2);
    let copied = take_copied_text(&mut pty);
    assert!(
        copied.contains("/tree") && copied.contains("/resume"),
        "welcome right-column copy includes right-column commands: {copied:?}"
    );
    assert!(
        !copied.contains("/config") && !copied.contains("/skills"),
        "welcome right-column copy excludes the neighboring left column: {copied:?}"
    );
}

#[test]
fn bounded_mouse_selection_completion_menu_copies_commands_not_transcript() {
    let fixture = Fixture::new("bounded-completion-menu");
    let server = MockChatServer::start(vec!["MENU_HIDDEN_REPLY"]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_sized(100, 30);
    wait_for(&mut pty, "Quick Start");
    pty.write("MENU_HIDDEN_PROMPT\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("MENU_HIDDEN_REPLY") && !status_line(screen).contains("running"),
        "transcript before bounded completion selection",
    );

    pty.write("/").unwrap();
    let popup = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Commands") && screen.contains("/config"),
        "completion popup for bounded mouse selection",
    );
    let (command_x, command_y) = text_position(&popup, "/config").unwrap();
    let _ = pty.take_osc52_payloads();
    mouse_drag(
        &mut pty,
        command_x,
        command_y,
        (command_x + 24).min(96),
        command_y + 2,
    );
    let copied = take_copied_text(&mut pty);
    assert!(
        copied.contains("/config"),
        "completion copy includes popup commands: {copied:?}"
    );
    assert!(
        !copied.contains("MENU_HIDDEN_PROMPT") && !copied.contains("MENU_HIDDEN_REPLY"),
        "completion copy excludes hidden transcript text: {copied:?}"
    );
    assert!(
        !copied.contains('│'),
        "completion copy excludes popup borders: {copied:?}"
    );
}

fn status_line(screen: &str) -> &str {
    screen
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
}

fn wait_for_screen(pty: &mut Pty, predicate: impl Fn(&str) -> bool, description: &str) -> String {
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
        output.contains("▶") && output.contains("/model"),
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
    fixture.suppress_official_extensions();
    fixture.install_no_auth_provider_with_model_count(1);
    let mut pty = fixture.spawn();
    let hub = wait_for(&mut pty, "Setup Checklist");
    assert!(
        hub.contains("mock (connected)"),
        "hub shows provider status: {hub:?}"
    );
    assert!(
        hub.contains("Start chatting"),
        "hub shows start action: {hub:?}"
    );

    pty.write("\r").unwrap();
    let provider = wait_for(&mut pty, "Connect a provider");
    assert!(
        provider.contains("Sign in to an installed provider"),
        "Enter opens provider sub-page: {provider:?}"
    );
    assert!(
        provider.contains("ctrl+s"),
        "provider sub-page shows scope action: {provider:?}"
    );
    assert!(
        !provider.contains("tab buttons"),
        "provider sub-page no longer uses nav-button hints: {provider:?}"
    );
    pty.write("\x1b").unwrap();
    let hub = wait_for(&mut pty, "Setup Checklist");
    assert!(
        hub.contains("1. Provider"),
        "Esc returns to checklist hub: {hub:?}"
    );

    pty.write("\x1b[B\r").unwrap();
    wait_for(&mut pty, "Choose your primary model");
    let model = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Choose your primary model") && screen.contains("m1"),
        "model sub-page catalog",
    );
    assert!(
        model.contains("m1"),
        "model sub-page renders catalog: {model:?}"
    );
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Setup Checklist");

    pty.write("\x1b[B\r").unwrap();
    let permissions = wait_for(&mut pty, "Review permission mode");
    assert!(
        permissions.contains("manual"),
        "permission choices render: {permissions:?}"
    );
    assert!(
        permissions.contains("tab steps"),
        "permission step advertises Tab step switching: {permissions:?}"
    );
    pty.write("\x1b[B").unwrap();
    pty.write("\x1b").unwrap();
    let cancelled = wait_for(&mut pty, "Setup Checklist");
    assert!(
        !cancelled.contains("Saved: permission mode updated"),
        "Esc cancels the permission selection without saving: {cancelled:?}"
    );
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Review permission mode");
    pty.write("\r").unwrap();
    let hub = wait_for(&mut pty, "Saved: permission mode updated");
    assert!(
        hub.contains("Setup Checklist"),
        "saving permissions returns to hub: {hub:?}"
    );

    pty.write("\x1b[B\r").unwrap();
    let editing = wait_for(&mut pty, "Choose file editing mode");
    assert!(
        editing.contains("exact"),
        "editing choices render: {editing:?}"
    );
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Setup Checklist");

    pty.write("\x1b[B\r").unwrap();
    let subagents = wait_for(&mut pty, "Subagent availability");
    assert!(
        subagents.contains("General subagent"),
        "subagent choices render: {subagents:?}"
    );
    assert!(
        !subagents.contains("external ACP"),
        "subagent page omits external-agent creation: {subagents:?}"
    );
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Setup Checklist");

    pty.write("\x1b[B\r").unwrap();
    let extensions = wait_for(&mut pty, "Add your own extension");
    assert!(
        extensions.contains("Custom LLM Provider"),
        "extension menu offers custom providers: {extensions:?}"
    );
    assert!(
        extensions.contains("Starter Lua Extension"),
        "extension menu offers starter scaffolds: {extensions:?}"
    );
    assert!(
        extensions.contains("Install existing extension"),
        "extension menu offers installs: {extensions:?}"
    );
    assert!(
        extensions.contains("Build with lh"),
        "extension menu offers AI authoring: {extensions:?}"
    );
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
    fixture.suppress_official_extensions();
    fixture.install_no_auth_provider_with_model_count(1);
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Setup Checklist");
    for _ in 0..5 {
        pty.write("\x1b[B").unwrap();
    }
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Add your own extension");
    pty.write("\x1b[B").unwrap();
    pty.write("\r").unwrap();
    let form = wait_for(&mut pty, "Create Starter Lua Extension");
    assert!(
        form.contains("↑↓"),
        "form advertises vertical field movement: {form:?}"
    );
    assert!(
        !form.contains("ctrl+enter"),
        "form does not advertise Ctrl+Enter: {form:?}"
    );
    pty.write("pty_tool").unwrap();
    for _ in 0..6 {
        pty.write("\x1b[B").unwrap();
    }
    pty.write("\r").unwrap();
    let screen = wait_for(&mut pty, "extension pty_tool ready");
    assert!(
        screen.contains("Add your own extension"),
        "successful creation returns to the extension menu: {screen:?}"
    );
    let manifest = fixture
        .home
        .join(".local/share/lh/extensions/pty_tool/extension.toml");
    assert!(
        manifest.is_file(),
        "starter manifest exists at {manifest:?}"
    );
    let text = std::fs::read_to_string(manifest).unwrap();
    assert!(text.contains("name = \"pty_tool\""));
    assert!(
        fixture
            .home
            .join(".local/share/lh/extensions/pty_tool/main.lua")
            .is_file()
    );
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
    assert!(
        output.contains("/skills"),
        "help shows skills command: {output:?}"
    );
    assert!(
        !output.contains("Clickanycommand"),
        "help no longer offers click-to-prefill: {output:?}"
    );
    pty.write("\x1b[6~").unwrap();
    pty.write("\x1b[6~").unwrap();
    let scrolled = wait_for_visible(&mut pty, "shortcuts");
    assert!(
        scrolled.contains("cycleapprovalmode"),
        "help lists the curated approval-mode row: {scrolled:?}"
    );
    assert!(
        !scrolled.contains("wordleft") && !scrolled.contains("deletebackward"),
        "help omits standard text-editing keys: {scrolled:?}"
    );
    pty.write("\x1b").unwrap();
    pty.read_for(Duration::from_millis(180));
    pty.write("z").unwrap();
    let output = wait_for_visible(&mut pty, "z");
    assert!(
        output.contains('z'),
        "composer accepts input after Esc: {output:?}"
    );

    pty.write("\x1bu").unwrap();
    pty.write("?").unwrap();
    pty.read_for(Duration::from_millis(250));
    let after_question = pty.screen_text();
    assert!(
        !after_question.contains("keys & commands"),
        "? no longer opens the help overlay: {after_question:?}"
    );
    assert!(
        after_question.contains('?'),
        "? is plain composer text now: {after_question:?}"
    );
    pty.write("\x1bu").unwrap();
    pty.write("\x1bOP").unwrap();
    pty.read_for(Duration::from_millis(250));
    let after_f1 = pty.screen_text();
    assert!(
        !after_f1.contains("keys & commands"),
        "F1 no longer opens the help overlay: {after_f1:?}"
    );
}

#[test]
fn deep_research_warns_when_no_web_tools_are_installed() {
    let fixture = Fixture::new("deep-research-no-web-tools");
    fixture.configured_mock();
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");
    pty.write("/deep-research\r").unwrap();
    let screen = wait_for_screen(
        &mut pty,
        |screen| visible(screen).contains("Noweb_searchorweb_fetchextension"),
        "deep_research warning about missing web tools",
    );
    assert!(
        screen.contains("install or enable"),
        "deep_research warning explains the next step: {screen:?}"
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
    assert!(
        overlay.contains("Answer ·"),
        "btw answer overlay opens: {overlay:?}"
    );
    pty.write("\r").unwrap();
    pty.read_for(Duration::from_millis(300));
    let still_open = pty.screen_text();
    assert!(
        still_open.contains("Answer ·"),
        "enter does not close btw: {still_open:?}"
    );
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
    assert!(
        compact.contains("msgs"),
        "resume shows message counts: {screen:?}"
    );
    assert!(
        compact.contains("open"),
        "resume marks the already-open session: {screen:?}"
    );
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
    assert_eq!(
        provider.matches("● active").count(),
        1,
        "login has one active input panel: {provider:?}"
    );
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
        assert!(
            std::time::Instant::now() < deadline,
            "export creates a Markdown transcript file"
        );
        pty.read_for(Duration::from_millis(30));
    };
    let markdown = std::fs::read_to_string(exported).expect("read exported transcript");
    assert!(
        markdown.starts_with("# lh transcript"),
        "export writes a Markdown transcript: {markdown:?}"
    );
    assert!(
        markdown.contains("hello export"),
        "export includes the user message: {markdown:?}"
    );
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
        &[
            ("HOME", fixture.home.to_str().unwrap()),
            ("TERM", "xterm-256color"),
        ],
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
    assert!(
        output.contains("helloworld"),
        "typed text echoes: {output:?}"
    );
    pty.write(&"\x7f".repeat(40)).unwrap();
    pty.write("/").unwrap();
    let menu = wait_for(&mut pty, "tab complete");
    assert!(
        menu.contains("search and select the session model"),
        "command menu shows descriptions: {menu:?}"
    );
    assert!(
        menu.contains("enter run"),
        "command menu shows action hints: {menu:?}"
    );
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
fn config_opens_through_completion_and_routes_to_deep_research() {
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
    assert!(
        popup.contains("Commands"),
        "slash completion popup renders: {popup:?}"
    );
    pty.write("\t").unwrap();
    pty.read_for(Duration::from_millis(180));
    pty.write("\r").unwrap();
    let hub = wait_for(&mut pty, "Model + effort cascade");
    assert!(
        hub.contains('╭'),
        "config panels use rounded borders: {hub:?}"
    );
    assert!(hub.contains("Config"), "config hub is rendered: {hub:?}");
    assert!(
        hub.contains("tab sections"),
        "config advertises Tab section switching: {hub:?}"
    );
    assert!(
        hub.contains("↑↓ move"),
        "config advertises arrow row movement: {hub:?}"
    );

    pty.write("\t").unwrap();
    let approvals = wait_for(&mut pty, "Permission mode");
    assert!(
        approvals.contains("Approvals"),
        "Tab opens the next config section: {approvals:?}"
    );
    pty.write("\x1b").unwrap();
    let hub = wait_for(&mut pty, "Permission mode, saved grants, trust");
    assert!(
        line_containing(&hub, "Approvals").is_some_and(|line| line.contains('▶')),
        "Esc returns to the hub with the current section selected: {hub:?}"
    );

    pty.write("\x1b[A\r").unwrap();
    let models = wait_for(&mut pty, "Model & Effort Cascade");
    assert!(
        models.contains("Primary"),
        "models page renders primary slot: {models:?}"
    );
    assert!(
        !models.contains("type to filter"),
        "config has no filter bar: {models:?}"
    );
    assert!(
        !models.contains("Connect a provider"),
        "models page has no connect-provider control: {models:?}"
    );
    assert!(
        !models.contains("Edit apply"),
        "exact editing hides edit-apply slot: {models:?}"
    );

    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Model + effort cascade");
    pty.write("\x1b[B\x1b[B\x1b[B\r").unwrap();
    let deep_research = wait_for(&mut pty, "Parallel scouts");
    let compact = visible(&deep_research);
    assert!(
        deep_research.contains("Deep Research"),
        "deep research page is rendered: {deep_research:?}"
    );
    assert!(
        deep_research.contains("Web Search Tools") && deep_research.contains("Web Fetch Tools"),
        "deep research keeps flat search and fetch sections: {deep_research:?}"
    );
    assert!(
        compact.contains("Parallelscouts"),
        "parallel scout row uses the accurate label: {deep_research:?}"
    );
    for absent in [
        "Subagents",
        "DynamicWorkflows",
        "Automation",
        "Custom search CSV",
        "Custom fetch CSV",
    ] {
        assert!(
            !deep_research.contains(absent),
            "config no longer contains {absent}: {deep_research:?}"
        );
    }
}

#[test]
fn config_choice_rows_step_inline_and_open_inline_dropdown() {
    let fixture = Fixture::new("config-choice-inline");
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
    wait_for(&mut pty, "Model & Effort Cascade");
    for _ in 0..3 {
        pty.write("\t").unwrap();
    }
    let page = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Default depth") && screen.contains("\u{2039} standard"),
        "deep research page with chevron-cued default depth row",
    );
    assert!(
        page.contains("\u{2039} standard \u{25be} \u{203a}"),
        "choice row renders inline chevron cues: {page:?}"
    );
    assert!(
        !page.contains("type to filter"),
        "choice rows no longer use a filter sub-view: {page:?}"
    );

    pty.write("\x1b[C").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| text_position(screen, "● active").is_some_and(|(x, _)| x > 24),
        "right arrow to move focus into the config body",
    );
    pty.write("\x1b[C").unwrap();
    let stepped = wait_for_screen(
        &mut pty,
        |screen| screen.contains("\u{2039} deep \u{25be} \u{203a}"),
        "right arrow to step the depth inline",
    );
    assert!(
        stepped.contains("Default depth"),
        "stepping stays on the same page: {stepped:?}"
    );
    wait_for_project_config_value(&fixture, "deep_research.default_depth", Some("deep"));

    pty.write("\x1b[D").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("\u{2039} standard \u{25be} \u{203a}"),
        "left arrow to step the depth back inline",
    );
    wait_for_project_config_value(&fixture, "deep_research.default_depth", Some("standard"));

    pty.write("\r").unwrap();
    let dropdown = wait_for_screen(
        &mut pty,
        |screen| screen.contains("\u{2713} standard") && screen.contains("very_deep"),
        "enter to open the inline dropdown",
    );
    assert!(
        dropdown.contains("quick") && dropdown.contains("deep"),
        "inline dropdown lists every option: {dropdown:?}"
    );

    pty.write("\x1b[B\x1b[B\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("\u{2039} very_deep \u{25be} \u{203a}"),
        "dropdown selection to write very_deep",
    );
    wait_for_project_config_value(&fixture, "deep_research.default_depth", Some("very_deep"));
}

fn wait_for_project_config_value(fixture: &Fixture, key: &str, expected: Option<&str>) {
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    loop {
        if fixture.project_config_value(key).as_deref() == expected {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "project config {key} becomes {expected:?}, got {:?}",
            fixture.project_config_value(key)
        );
        std::thread::sleep(Duration::from_millis(30));
    }
}

#[test]
fn config_deep_research_tool_selection_writes_none_and_reset_restores_default() {
    let fixture = Fixture::new("config-deep-research-tools");
    fixture.configured_mock();
    fixture.install_mock_web_tools();
    let mut pty = fixture.spawn_sized(80, 34);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "Model + effort cascade");
    pty.write("\x1b[B\x1b[B\x1b[B\r").unwrap();
    let deep_research = wait_for(&mut pty, "Parallel scouts");
    for expected in [
        "quick — 2 rounds, 24k tok, up to 2 scouts",
        "standard — 4 rounds, 64k tok, up to 3 scouts (default)",
        "deep — 7 rounds, 140k tok, up to 4 scouts",
        "very_deep — 12 rounds, 300k tok, up to 5 scouts",
        "Queries all enabled search tools and merges results.",
        "Tries enabled fetch tools in order as fallbacks.",
        "All installed (default)",
        "mock_search",
        "mock_fetch",
    ] {
        assert!(
            deep_research.contains(expected),
            "deep_research page includes {expected}: {deep_research:?}"
        );
    }
    for absent in [
        "Custom search CSV",
        "Custom fetch CSV",
        "runner",
        "Subagents",
        "DynamicWorkflows",
    ] {
        assert!(
            !deep_research.contains(absent),
            "deep_research page omits {absent}: {deep_research:?}"
        );
    }

    pty.write("\x1b[B\x1b[B\x1b[B\x1b[B\r").unwrap();
    wait_for_project_config_value(&fixture, "deep_research.search_tools", Some("none"));
    let disabled = wait_for(&mut pty, "Disabled (0 tools)");
    assert!(
        disabled.contains("mock_search") && disabled.contains("✗ off"),
        "last search tool off leaves an explicitly disabled row: {disabled:?}"
    );

    pty.write("\x1b[A\r").unwrap();
    wait_for_project_config_value(&fixture, "deep_research.search_tools", None);
    let restored = wait_for(&mut pty, "All installed (default)");
    assert!(
        restored.contains("mock_search") && restored.contains("✓ on (default)"),
        "reset restores all-installed default search selection: {restored:?}"
    );
}

#[test]
fn config_deep_research_use_all_overrides_shadowed_global_custom() {
    let fixture = Fixture::new("config-deep-research-shadowed-global");
    fixture.configured_mock();
    fixture.install_mock_web_tools();
    fixture.configure_scoped_value(
        "deep_research.search_tools",
        "none",
        lh_core::WriteScope::Global,
    );
    fixture.configure_project_value("deep_research.search_tools", "none");
    let mut pty = fixture.spawn_sized(80, 34);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "Model + effort cascade");
    pty.write("\x1b[B\x1b[B\x1b[B\r").unwrap();
    wait_for(&mut pty, "Parallel scouts");
    pty.write("\x1b[B\x1b[B\x1b[B\r").unwrap();
    wait_for_project_config_value(&fixture, "deep_research.search_tools", Some("*"));
    let restored = wait_for(&mut pty, "All installed");
    assert!(
        restored.contains("mock_search") && restored.contains("✓ on"),
        "use all installed overrides a shadowed global custom selection: {restored:?}"
    );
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
    assert_eq!(
        initial.matches("● active").count(),
        1,
        "exactly one config pane is active: {initial:?}"
    );
    assert!(
        initial.contains("tab sections"),
        "config advertises Tab sections: {initial:?}"
    );
    assert!(
        initial.contains("←→ pane/value"),
        "split config advertises pane arrows: {initial:?}"
    );
    assert!(
        !initial.contains("tab categories"),
        "Tab no longer means pane focus: {initial:?}"
    );
    let (initial_active_x, _) = text_position(&initial, "● active").unwrap();
    assert!(
        initial_active_x < 24,
        "wide config opens focused on the config rail: {initial:?}"
    );
    assert!(
        initial.contains("enter open"),
        "rail focus advertises opening the body instead of editing a body row: {initial:?}"
    );

    pty.write("\t").unwrap();
    let approvals = wait_for(&mut pty, "Permission mode");
    assert!(
        approvals.contains("Approvals"),
        "Tab switches to the next top-level config section: {approvals:?}"
    );
    let (tab_active_x, _) = text_position(&approvals, "● active").unwrap();
    assert!(
        tab_active_x < 24,
        "Tab preserves rail focus instead of switching panes: {approvals:?}"
    );

    pty.write("\x1b[Z").unwrap();
    let models = wait_for(&mut pty, "Model & Effort Cascade");
    assert!(
        models.contains("Primary"),
        "Shift+Tab switches back to the previous config section: {models:?}"
    );
    let (backtab_active_x, _) = text_position(&models, "● active").unwrap();
    assert!(
        backtab_active_x < 24,
        "Shift+Tab preserves rail focus instead of switching panes: {models:?}"
    );

    pty.write("\x1b[C").unwrap();
    let body_focus = wait_for_screen(
        &mut pty,
        |screen| text_position(screen, "● active").is_some_and(|(x, _)| x > 24),
        "right arrow to focus the config body",
    );
    assert!(
        body_focus.contains("Model & Effort Cascade"),
        "Right enters the body without changing sections: {body_focus:?}"
    );
    assert!(
        body_focus.contains("enter change"),
        "body focus advertises the selected row action: {body_focus:?}"
    );

    pty.write("\t").unwrap();
    let approvals_body = wait_for(&mut pty, "Permission mode");
    let (approvals_body_x, _) = text_position(&approvals_body, "● active").unwrap();
    assert!(
        approvals_body_x > 24,
        "Tab preserves body focus instead of switching panes: {approvals_body:?}"
    );
    pty.write("\x1b[Z").unwrap();
    wait_for(&mut pty, "Model & Effort Cascade");

    for _ in 0..4 {
        pty.write("\t").unwrap();
    }
    let extension_preview = wait_for(&mut pty, "Add your own extension");
    assert!(
        extension_preview.contains("Extensions"),
        "repeated Tab cycles to the extensions section: {extension_preview:?}"
    );
    pty.write("\x1b[C").unwrap();
    let extensions = wait_for_screen(
        &mut pty,
        |screen| {
            screen.contains("Add your own extension")
                && text_position(screen, "● active").is_some_and(|(x, _)| x > 24)
        },
        "right arrow to focus the extensions body",
    );
    assert!(
        !extensions.contains("Reload extensions"),
        "extensions page no longer exposes a reload button: {extensions:?}"
    );
    assert_eq!(
        extensions.matches("● active").count(),
        1,
        "extensions focus exactly one body pane: {extensions:?}"
    );
    let (extensions_active_x, _) = text_position(&extensions, "● active").unwrap();
    assert!(
        extensions_active_x > 24,
        "Right focuses the extensions body pane: {extensions:?}"
    );
}

#[test]
fn skills_catalog_prefill_completion_and_file_completion_work() {
    let fixture = Fixture::new("skills-completion");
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
    std::fs::write(
        tmp_dir.join(".round-five-ignore-target.txt"),
        "FILE_CONTENT_SENTINEL_9431\n",
    )
    .unwrap();
    let server = MockChatServer::start(vec!["FILE_REFERENCE_REPLY"]);
    fixture.configured_mock_server(&server.base_url());

    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");
    pty.write("/skills\r").unwrap();
    let skills = wait_for_screen(
        &mut pty,
        |screen| screen.contains(".agents/skills/round-five-catalog/SKILL.md"),
        "skills overlay to show project skill path",
    );
    assert!(
        skills.contains("A catalog fixture"),
        "skills row shows description: {skills:?}"
    );
    assert!(
        skills.contains("move"),
        "skills action bar explains row movement: {skills:?}"
    );
    assert!(
        skills.contains(".agents/skills/round-five-catalog/SKILL.md"),
        "skills row shows project path: {skills:?}"
    );

    pty.write("\r").unwrap();
    let prefilled = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Quick Start") && screen.contains("/round-five-catalog"),
        "skills prefill to return to workspace",
    );
    assert!(
        prefilled.contains("Quick Start"),
        "Enter returns to workspace instead of invoking: {prefilled:?}"
    );
    assert!(
        prefilled.contains("/round-five-catalog"),
        "Enter prefills skill invocation: {prefilled:?}"
    );
    assert!(
        !prefilled.contains("Skill catalog fixture instructions"),
        "prefill does not invoke skill: {prefilled:?}"
    );

    clear_composer(&mut pty);
    pty.write("/round-five-cat").unwrap();
    let completion = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Commands") && screen.contains("/round-five-catalog"),
        "slash popup to show skill completion",
    );
    assert!(
        completion.contains("Commands"),
        "slash popup shows skill completion: {completion:?}"
    );
    pty.write("\t").unwrap();
    let inserted = wait_for_screen(
        &mut pty,
        |screen| !screen.contains("Commands") && screen.contains("/round-five-catalog"),
        "Tab to accept skill completion and close popup",
    );
    assert!(
        inserted.contains("/round-five-catalog"),
        "Tab inserts the completed skill: {inserted:?}"
    );
    assert!(
        !inserted.contains("Commands"),
        "slash completion popup closes after Tab: {inserted:?}"
    );

    clear_composer(&mut pty);
    pty.write("@tmp/.round-five-ignore-tar").unwrap();
    let file_popup = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Files") && screen.contains("tmp/.round-five-ignore-target.txt"),
        "file popup to show ignored hidden file",
    );
    assert!(
        file_popup.contains("Files"),
        "hidden ignored file appears in file completion: {file_popup:?}"
    );
    pty.write("\t").unwrap();
    pty.read_for(Duration::from_millis(250));
    pty.write("x").unwrap();
    let accepted = wait_for_screen(
        &mut pty,
        |screen| !screen.contains("Files") && screen.contains("tmp/.round-five-ignore-target.txt"),
        "Tab to accept ignored hidden file and close popup",
    );
    assert!(
        !accepted.contains("Files"),
        "file completion popup closes after Tab: {accepted:?}"
    );
    assert!(
        accepted.contains("@tmp/.round-five-ignore-target.txt"),
        "Tab accepts the ignored hidden file citation with its leading @: {accepted:?}"
    );

    pty.write("\x7f\x7f").unwrap();
    let reopened = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Files") && screen.contains("tmp/.round-five-ignore-target.txt"),
        "backspacing into the accepted citation to reopen file completion",
    );
    assert!(
        reopened.contains("Files"),
        "backspacing into the citation reopens file completion: {reopened:?}"
    );
    pty.write("\t").unwrap();
    pty.read_for(Duration::from_millis(250));
    let reaccepted = wait_for_screen(
        &mut pty,
        |screen| !screen.contains("Files") && screen.contains("@tmp/.round-five-ignore-target.txt"),
        "accepting the reopened file completion",
    );
    assert_eq!(
        reaccepted
            .matches("@tmp/.round-five-ignore-target.txt")
            .count(),
        1,
        "re-completion keeps exactly one leading @: {reaccepted:?}"
    );
    assert!(
        !reaccepted.contains("@@tmp/.round-five-ignore-target.txt"),
        "re-completion does not produce @@: {reaccepted:?}"
    );

    pty.write("\r").unwrap();
    let replied = wait_for_screen(
        &mut pty,
        |screen| screen.contains("FILE_REFERENCE_REPLY"),
        "mock reply for file citation prompt",
    );
    assert!(
        replied.contains("FILE_REFERENCE_REPLY"),
        "file citation prompt completes: {replied:?}"
    );
    let requests = server.recorded_requests();
    assert_eq!(requests.len(), 1, "recorded requests: {requests:?}");
    assert!(
        requests[0].contains("@tmp/.round-five-ignore-target.txt"),
        "model request keeps the literal citation: {requests:?}"
    );
    assert!(
        !requests[0].contains("FILE_CONTENT_SENTINEL_9431"),
        "model request does not expand file contents: {requests:?}"
    );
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
    assert!(
        effort.contains("←→"),
        "effort stage advertises horizontal stepping: {effort:?}"
    );
    assert!(
        !effort.contains("←→/↑↓"),
        "effort footer does not advertise vertical stepping: {effort:?}"
    );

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
    assert_eq!(
        after_down, "0",
        "Down does not step the horizontal effort slider"
    );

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
    let setup_fixture = Fixture::new("model-mouse-scroll-setup");
    setup_fixture.suppress_official_extensions();
    setup_fixture.install_no_auth_provider_with_model_count(30);
    let mut setup_pty = setup_fixture.spawn();
    wait_for(&mut setup_pty, "Setup Checklist");
    setup_pty.write("\x1b[B\r").unwrap();
    let setup_model = wait_for(&mut setup_pty, "showing 1-");
    assert!(
        setup_model.contains("Choose your primary model"),
        "setup model page renders its catalog: {setup_model:?}"
    );
    let setup_m1 = line_containing(&setup_model, "m1")
        .unwrap_or_else(|| panic!("setup m1 row visible: {setup_model:?}"));
    assert!(
        setup_m1.contains('▶'),
        "setup m1 initially holds the selection gutter: {setup_model:?}"
    );
    let (setup_m1_x, setup_m1_y) = text_position(&setup_model, "m1").unwrap();
    mouse_wheel_down(&mut setup_pty, setup_m1_x, setup_m1_y);
    let setup_scrolled = wait_for(&mut setup_pty, "showing 4-");
    assert!(
        !line_containing(&setup_scrolled, "m4").is_some_and(|line| line.contains('▶')),
        "setup model wheel scroll does not move selection to m4: {setup_scrolled:?}"
    );
    drop(setup_pty);
    drop(setup_fixture);

    let fixture = Fixture::new("model-mouse-scroll");
    fixture.configured_mock_with_model_count(30);
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");
    pty.write("/model\r").unwrap();
    let initial = wait_for(&mut pty, "showing 1-");
    let initial_m1 =
        line_containing(&initial, "m1").unwrap_or_else(|| panic!("m1 row visible: {initial:?}"));
    assert!(
        initial_m1.contains('▶'),
        "m1 initially holds the selection gutter: {initial:?}"
    );
    assert!(
        initial_m1.contains('✓'),
        "m1 initially holds the active marker: {initial:?}"
    );
    assert!(
        status_line(&initial).contains("m1"),
        "boot status line shows m1: {initial:?}"
    );
    assert!(
        initial.contains("↑↓ move"),
        "model picker keeps a minimal row-movement footer: {initial:?}"
    );
    assert!(
        initial.contains("esc cancel"),
        "model footer advertises cancel: {initial:?}"
    );
    pty.write("\t").unwrap();
    pty.read_for(Duration::from_millis(120));
    let after_tab = pty.screen_text();
    assert!(
        line_containing(&after_tab, "m1").is_some_and(|line| line.contains('▶')),
        "Tab does not move the model list selection: {after_tab:?}"
    );
    assert!(
        after_tab.contains("type to filter"),
        "Tab leaves the model picker open: {after_tab:?}"
    );
    let (m1_x, m1_y) = text_position(&initial, "m1").unwrap();

    mouse_wheel_down(&mut pty, m1_x, m1_y);
    let scrolled = wait_for(&mut pty, "showing 4-");
    assert!(
        scrolled.contains("m4"),
        "wheel scrolls the list range without keyboard selection movement: {scrolled:?}"
    );
    assert!(
        !line_containing(&scrolled, "m4").is_some_and(|line| line.contains('▶')),
        "wheel alone does not move the selection gutter to m4: {scrolled:?}"
    );

    pty.write("\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("type to filter"),
        "wheel-only two-step commit to close the model picker",
    );
    pty.write("/model\r").unwrap();
    let reopened = wait_for_screen(
        &mut pty,
        |screen| {
            line_containing(screen, "m1")
                .is_some_and(|line| line.contains('▶') && line.contains('✓'))
        },
        "reopened picker to reload m1 as the selected active model",
    );
    let reopened_m1 = line_containing(&reopened, "m1")
        .unwrap_or_else(|| panic!("m1 remains in the reopened initial range: {reopened:?}"));
    assert!(
        reopened_m1.contains('▶'),
        "reopened picker keeps the selection gutter on m1: {reopened:?}"
    );
    assert!(
        reopened_m1.contains('✓'),
        "Enter twice after wheel-only scrolling still commits active m1: {reopened:?}"
    );
    assert!(
        status_line(&reopened).contains("m1"),
        "reopened picker keeps status model m1: {reopened:?}"
    );

    let (m1_x, m1_y) = text_position(&reopened, "m1").unwrap();
    mouse_wheel_down(&mut pty, m1_x, m1_y);
    let scrolled_again = wait_for(&mut pty, "showing 4-");
    let (track_x, _) = thumb_position(&scrolled_again)
        .unwrap_or_else(|| panic!("model list scrollbar thumb visible: {scrolled_again:?}"));
    let (_, bottom_row_y) = text_position(&scrolled_again, "m5")
        .unwrap_or_else(|| panic!("bottom visible model row present: {scrolled_again:?}"));
    mouse_click(&mut pty, track_x, bottom_row_y);
    let paged = wait_for_screen(
        &mut pty,
        |screen| screen.contains("showing 9-"),
        "track click to page the model list",
    );
    let (thumb_x, thumb_y) = thumb_position(&paged)
        .unwrap_or_else(|| panic!("thumb remains visible after paging: {paged:?}"));
    let (_, drag_bottom_y) = text_position(&paged, "m13")
        .unwrap_or_else(|| panic!("bottom visible row present after paging: {paged:?}"));
    mouse_drag(&mut pty, thumb_x, thumb_y, thumb_x, drag_bottom_y);
    let dragged = wait_for_screen(
        &mut pty,
        |screen| screen.contains("m29"),
        "thumb drag to reach the end of the model list",
    );
    assert!(
        dragged.contains("m29"),
        "dragging the thumb reaches the final model rows: {dragged:?}"
    );

    let (m29_x, m29_y) = text_position(&dragged, "m29")
        .unwrap_or_else(|| panic!("m29 visible after thumb drag: {dragged:?}"));
    mouse_click(&mut pty, m29_x, m29_y);
    let clicked = wait_for_screen(
        &mut pty,
        |screen| line_containing(screen, "m29").is_some_and(|line| line.contains('▶')),
        "click to move the selection gutter to m29",
    );
    assert!(
        line_containing(&clicked, "m29").is_some_and(|line| line.contains('▶')),
        "clicking a visible row moves the selection gutter to m29: {clicked:?}"
    );
    pty.write("\r").unwrap();
    let committed = wait_for_screen(
        &mut pty,
        |screen| !screen.contains("type to filter") && status_line(screen).contains("m29"),
        "clicked model commit to reach the status line",
    );
    assert!(
        status_line(&committed).contains("m29"),
        "final status line shows the clicked model: {committed:?}"
    );
}

enum MockChatReply {
    Text(String),
    ToolCall {
        call_id: String,
        name: String,
        args: serde_json::Value,
    },
}

struct MockChatServer {
    port: u16,
    shutdown: std::sync::Arc<std::sync::atomic::AtomicBool>,
    recorded: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl MockChatServer {
    fn start(replies: Vec<&str>) -> Self {
        Self::start_replies(
            replies
                .into_iter()
                .map(|reply| MockChatReply::Text(reply.to_owned()))
                .collect(),
        )
    }

    fn start_tool_then_text(
        call_id: &str,
        name: &str,
        args: serde_json::Value,
        text: &str,
    ) -> Self {
        Self::start_replies(vec![
            MockChatReply::ToolCall {
                call_id: call_id.to_owned(),
                name: name.to_owned(),
                args,
            },
            MockChatReply::Text(text.to_owned()),
        ])
    }

    fn start_replies(replies: Vec<MockChatReply>) -> Self {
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
        let queue = Arc::new(Mutex::new(replies.into_iter().collect::<VecDeque<_>>()));
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let recorded_requests = Arc::clone(&recorded);
        let flag = Arc::clone(&shutdown);
        let handle = std::thread::spawn(move || {
            while !flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream.set_nonblocking(false).unwrap();
                        let queue = Arc::clone(&queue);
                        let recorded_requests = Arc::clone(&recorded_requests);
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
                                                    content_length =
                                                        val.trim().parse().unwrap_or(0);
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
                            let mut request_body = String::new();
                            if let Some(end) = header_end {
                                request_body = String::from_utf8_lossy(
                                    &buf[end..buf.len().min(end + content_length)],
                                )
                                .to_string();
                                recorded_requests.lock().unwrap().push(request_body.clone());
                            }
                            let reply = queue.lock().unwrap().pop_front().unwrap_or_else(|| {
                                MockChatReply::Text("FALLBACK_REPLY".to_owned())
                            });
                            let streaming = request_body.contains("\"stream\":true");
                            let (content_type, response_body) = match reply {
                                MockChatReply::Text(text) if streaming => {
                                    let delta = serde_json::json!({
                                        "choices": [{ "delta": { "content": text }, "finish_reason": serde_json::Value::Null }]
                                    });
                                    let done = serde_json::json!({
                                        "choices": [{ "delta": {}, "finish_reason": "stop" }],
                                        "usage": { "prompt_tokens": 120, "completion_tokens": 15 }
                                    });
                                    (
                                        "text/event-stream",
                                        format!("data: {delta}

data: {done}

data: [DONE]

"),
                                    )
                                }
                                MockChatReply::Text(text) => (
                                    "application/json",
                                    serde_json::json!({
                                        "choices": [{
                                            "message": { "content": text },
                                            "finish_reason": "stop"
                                        }],
                                        "usage": {
                                            "prompt_tokens": 120,
                                            "completion_tokens": 15
                                        }
                                    })
                                    .to_string(),
                                ),
                                MockChatReply::ToolCall { call_id, name, args } if streaming => {
                                    let delta = serde_json::json!({
                                        "choices": [{
                                            "delta": {
                                                "tool_calls": [{
                                                    "index": 0,
                                                    "id": call_id,
                                                    "function": { "name": name, "arguments": args.to_string() }
                                                }]
                                            },
                                            "finish_reason": "tool_calls"
                                        }],
                                        "usage": { "prompt_tokens": 120, "completion_tokens": 15 }
                                    });
                                    (
                                        "text/event-stream",
                                        format!("data: {delta}

data: [DONE]

"),
                                    )
                                }
                                MockChatReply::ToolCall { call_id, name, args } => (
                                    "application/json",
                                    serde_json::json!({
                                        "choices": [{
                                            "message": {
                                                "tool_calls": [{
                                                    "id": call_id,
                                                    "type": "function",
                                                    "function": { "name": name, "arguments": args.to_string() }
                                                }]
                                            },
                                            "finish_reason": "tool_calls"
                                        }],
                                        "usage": {
                                            "prompt_tokens": 120,
                                            "completion_tokens": 15
                                        }
                                    })
                                    .to_string(),
                                ),
                            };
                            let response = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
                                response_body.len()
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
            recorded,
            handle: Some(handle),
        }
    }

    fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn recorded_requests(&self) -> Vec<String> {
        self.recorded.lock().unwrap().clone()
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
    assert!(
        after_first.contains("FIRST_PROMPT"),
        "first prompt rendered: {after_first:?}"
    );

    pty.write("SECOND_PROMPT\r").unwrap();
    let after_second = wait_for_screen(
        &mut pty,
        |screen| screen.contains("BETA_REPLY") && !status_line(screen).contains("running"),
        "second turn reply",
    );
    assert!(
        after_second.contains("SECOND_PROMPT"),
        "second prompt rendered: {after_second:?}"
    );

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
    assert!(
        rewound.contains("FIRST_PROMPT"),
        "first prompt stays rendered: {rewound:?}"
    );
    assert!(
        !status_line(&rewound).contains("ctx"),
        "ctx indicator cleared after rewind: {rewound:?}"
    );
    assert!(
        !status_line(&rewound).contains("cache"),
        "cache indicator cleared after rewind: {rewound:?}"
    );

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
        assert!(
            std::time::Instant::now() < deadline,
            "export creates a Markdown transcript file"
        );
        pty.read_for(Duration::from_millis(30));
    };
    let markdown = std::fs::read_to_string(exported).expect("read exported transcript");
    assert!(
        markdown.contains("FIRST_PROMPT") && markdown.contains("ALPHA_REPLY"),
        "export contains active branch: {markdown:?}"
    );
    assert!(
        !markdown.contains("SECOND_PROMPT") && !markdown.contains("BETA_REPLY"),
        "export excludes rewound turns: {markdown:?}"
    );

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
    assert!(
        !at_start.contains("Quick Start"),
        "welcome screen is not shown when rewound to start: {at_start:?}"
    );
    assert!(
        at_start.contains("FIRST_PROMPT"),
        "composer is prefilled with FIRST_PROMPT: {at_start:?}"
    );
}

#[test]
fn fork_and_clone_copy_the_full_tree_and_preserve_the_source() {
    let fixture = Fixture::new("fork-active-branch");
    let server = MockChatServer::start(vec!["ALPHA_REPLY", "BETA_REPLY", "GAMMA_REPLY"]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_sized(100, 30);
    wait_for(&mut pty, "Quick Start");
    create_branching_conversation(&mut pty);

    let source_id = only_session_id(&fixture.root);
    let source_before = wait_for_session_snapshot(
        &fixture.root,
        &source_id,
        |snapshot| user_texts(&snapshot.all).len() == 3 && turn_boundaries(&snapshot.all) == 3,
        "source branch fixture",
    );
    std::fs::write(fixture.root.join("fork-watch.txt"), "before fork\n").unwrap();
    let before_ids = session_ids(&fixture.root);

    write_command_once_input_settles(
        &mut pty,
        "/fork",
        |_screen| session_ids(&fixture.root) != before_ids,
        "fork session database after typing /fork",
    );
    let fork_id = wait_for_new_session_id(&fixture.root, &before_ids);
    let fork = wait_for_session_snapshot(
        &fixture.root,
        &fork_id,
        |snapshot| {
            user_texts(&snapshot.all).len() == 3
                && user_texts(&snapshot.active).len() == 2
                && snapshot.metadata.model == source_before.metadata.model
        },
        "forked active branch copy",
    );
    assert_eq!(
        user_texts(&fork.active),
        vec!["FIRST_PROMPT".to_owned(), "GAMMA_PROMPT".to_owned()],
        "fork preserves the active branch as the visible conversation"
    );
    assert_eq!(
        user_texts(&fork.all),
        vec![
            "FIRST_PROMPT".to_owned(),
            "SECOND_PROMPT".to_owned(),
            "GAMMA_PROMPT".to_owned()
        ],
        "fork copies the full tree including the inactive sibling branch"
    );
    assert!(
        fork.metadata.parent.is_none(),
        "fork is a top-level session: {:?}",
        fork.metadata
    );
    assert_eq!(
        fork.metadata.model, source_before.metadata.model,
        "fork preserves the session model"
    );

    let source_after = wait_for_session_snapshot(
        &fixture.root,
        &source_id,
        |snapshot| user_texts(&snapshot.all).len() == 3,
        "source after fork",
    );
    assert_eq!(
        graph_signature(&source_after.all),
        graph_signature(&source_before.all),
        "fork leaves every source branch untouched"
    );
    assert_eq!(
        user_texts(&source_after.active),
        vec!["FIRST_PROMPT".to_owned(), "GAMMA_PROMPT".to_owned()],
        "fork leaves the source active leaf unchanged"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("fork-watch.txt")).unwrap(),
        "before fork\n",
        "fork does not rewind or modify workspace files"
    );

    let before_clone_ids = session_ids(&fixture.root);
    write_command_once_input_settles(
        &mut pty,
        "/clone",
        |_screen| session_ids(&fixture.root) != before_clone_ids,
        "clone session database after typing /clone",
    );
    let clone_id = wait_for_new_session_id(&fixture.root, &before_clone_ids);
    let clone = wait_for_session_snapshot(
        &fixture.root,
        &clone_id,
        |snapshot| user_texts(&snapshot.all).len() == 3 && user_texts(&snapshot.active).len() == 2,
        "clone full-tree copy",
    );
    assert_eq!(
        user_texts(&clone.active),
        vec!["FIRST_PROMPT".to_owned(), "GAMMA_PROMPT".to_owned()],
        "/clone alias copies the same active branch"
    );
    assert_eq!(
        user_texts(&clone.all),
        user_texts(&fork.all),
        "/clone alias copies the same full tree as /fork"
    );

    let picker = write_command_once_input_settles(
        &mut pty,
        "/resume",
        |screen| visible(screen).contains("showing1-3of3"),
        "resume picker listing source and copies",
    );
    assert!(
        visible(&picker).contains("showing1-3of3"),
        "source and both copies are listed in /resume: {picker:?}"
    );
    pty.write("\x1b[B\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("type to filter sessions"),
        "selecting the second session in /resume",
    );
}

#[test]
fn fork_preserves_compaction_boundaries_and_plan_entries() {
    let fixture = Fixture::new("fork-compaction-plan");
    let long_alpha = concat!(
        "ALPHA_LONG_REPLY ",
        "alpha context alpha context alpha context alpha context alpha context ",
        "alpha context alpha context alpha context alpha context alpha context"
    );
    let server = MockChatServer::start(vec![
        long_alpha,
        "BETA_LONG_REPLY beta context beta context beta context beta context beta context",
        "COMPACTED_SUMMARY",
        "FOLLOWUP_AFTER_FORK_REPLY",
    ]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_sized(100, 30);
    wait_for(&mut pty, "Quick Start");
    submit_prompt(
        &mut pty,
        "COMPACT_ONE_LONG_PROMPT with enough words to make the compacted span substantially larger than the summary",
        "ALPHA_LONG_REPLY",
    );
    submit_prompt(&mut pty, "COMPACT_TWO_PROMPT", "BETA_LONG_REPLY");

    pty.write("/plan\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("Session Plan"),
        "plan overlay",
    );
    pty.write("a").unwrap();
    pty.read_for(Duration::from_millis(100));
    pty.write("PLAN_KEEP").unwrap();
    pty.write("\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("PLAN_KEEP") && screen.contains("in system prompt"),
        "plan entry saved in overlay",
    );
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("Session Plan"),
        "plan overlay closes",
    );

    pty.write("/compact\r").unwrap();
    pty.read_for(Duration::from_millis(120));
    pty.write("\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("compacted · above summarized"),
        "manual compaction completes",
    );
    let before_ids = session_ids(&fixture.root);
    write_command_once_input_settles(
        &mut pty,
        "/fork",
        |_screen| session_ids(&fixture.root) != before_ids,
        "fork session database after typing /fork",
    );
    let fork_id = wait_for_new_session_id(&fixture.root, &before_ids);
    let fork = wait_for_session_snapshot(
        &fixture.root,
        &fork_id,
        |snapshot| {
            snapshot
                .active
                .iter()
                .any(|entry| entry.kind == lh_core::EntryKind::CompactionSummary)
        },
        "forked compaction summary copy",
    );
    assert!(
        fork.active
            .iter()
            .any(|entry| entry.kind == lh_core::EntryKind::CompactionSummary),
        "fork copies the compaction summary entry"
    );

    wait_for_screen(
        &mut pty,
        |screen| screen.contains("copied session"),
        "copied session opens active before follow-up",
    );
    submit_prompt(&mut pty, "FOLLOWUP_AFTER_FORK", "FOLLOWUP_AFTER_FORK_REPLY");
    let requests = server.recorded_requests();
    assert_eq!(requests.len(), 4, "recorded requests: {requests:?}");
    let followup = &requests[3];
    assert!(
        followup.contains("COMPACTED_SUMMARY"),
        "forked follow-up uses the copied compaction summary: {followup:?}"
    );
    assert!(
        followup.contains("PLAN_KEEP"),
        "forked follow-up uses the copied session plan: {followup:?}"
    );
    assert!(
        !followup.contains("COMPACT_ONE_LONG_PROMPT"),
        "forked follow-up does not resurrect compacted entries: {followup:?}"
    );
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
        Self::start_inner(first_chunk, second_chunk, follow_up_reply)
    }

    fn start_inner(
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
                                                    content_length =
                                                        val.trim().parse().unwrap_or(0);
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
                            let gated = turn_index == 0;
                            if gated {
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

#[test]
fn fork_warns_while_a_turn_is_running() {
    let fixture = Fixture::new("fork-busy");
    let (server, release_tx) = GatedStreamingChatServer::start(
        "BUSY_HEAD".to_owned(),
        "BUSY_TAIL".to_owned(),
        "BUSY_FOLLOWUP".to_owned(),
    );
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_sized(100, 24);
    wait_for(&mut pty, "Quick Start");
    pty.write("RUNNING_PROMPT\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("BUSY_HEAD") && status_line(screen).contains("running"),
        "gated turn is running",
    );
    let before_ids = session_ids(&fixture.root);

    pty.write("/fork\r").unwrap();
    let warned = wait_for_screen(
        &mut pty,
        |screen| screen.contains("cannot copy the conversation while a turn runs"),
        "busy fork warning",
    );
    assert!(
        warned.contains("cannot copy the conversation while a turn runs"),
        "fork is blocked while the turn runs: {warned:?}"
    );
    assert_eq!(
        session_ids(&fixture.root),
        before_ids,
        "busy fork does not create a partial session database"
    );
    release_tx.send(()).unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("BUSY_TAIL") && !status_line(screen).contains("running"),
        "gated turn completes",
    );
}

#[test]
fn clone_copies_the_full_tree_and_isolates_sessions_and_grants() {
    let fixture = Fixture::new("clone-full-tree");
    let server = MockChatServer::start(vec![
        "ALPHA_REPLY",
        "BETA_REPLY",
        "GAMMA_REPLY",
        "CLONE_FOLLOWUP_REPLY",
        "SOURCE_FOLLOWUP_REPLY",
    ]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_sized(100, 30);
    wait_for(&mut pty, "Quick Start");
    create_branching_conversation(&mut pty);
    let source_id = only_session_id(&fixture.root);
    let source_before = wait_for_session_snapshot(
        &fixture.root,
        &source_id,
        |snapshot| user_texts(&snapshot.all).len() == 3 && turn_boundaries(&snapshot.all) == 3,
        "source branching tree before clone",
    );
    record_session_grant(&fixture.root, &source_id);
    assert_eq!(session_grant_count(&fixture.root, &source_id), 1);
    let before_ids = session_ids(&fixture.root);

    pty.write("/clone\r").unwrap();
    let clone_id = wait_for_new_session_id(&fixture.root, &before_ids);
    let clone = wait_for_session_snapshot(
        &fixture.root,
        &clone_id,
        |snapshot| snapshot.all.len() == source_before.all.len(),
        "full-tree clone copy",
    );
    assert_eq!(
        graph_signature(&clone.all),
        graph_signature(&source_before.all),
        "clone preserves the complete branching graph"
    );
    assert_eq!(
        user_texts(&clone.active),
        vec!["FIRST_PROMPT".to_owned(), "GAMMA_PROMPT".to_owned()],
        "clone keeps the same active branch leaf"
    );
    assert!(
        clone.metadata.parent.is_none(),
        "clone is a top-level session: {:?}",
        clone.metadata
    );
    assert_eq!(
        session_grant_count(&fixture.root, &clone_id),
        0,
        "clone does not inherit one-off session approval grants"
    );
    assert_eq!(
        session_grant_count(&fixture.root, &source_id),
        1,
        "source session grant remains intact"
    );

    wait_for_screen(
        &mut pty,
        |screen| screen.contains("copied session"),
        "copied session opens active before follow-up",
    );
    submit_prompt(&mut pty, "CLONE_FOLLOWUP", "CLONE_FOLLOWUP_REPLY");
    let clone_after = wait_for_session_snapshot(
        &fixture.root,
        &clone_id,
        |snapshot| user_texts(&snapshot.all).contains(&"CLONE_FOLLOWUP".to_owned()),
        "clone follow-up write",
    );
    let source_after_clone_write = wait_for_session_snapshot(
        &fixture.root,
        &source_id,
        |snapshot| user_texts(&snapshot.all).len() == 3,
        "source after clone write",
    );
    assert!(
        user_texts(&clone_after.all).contains(&"CLONE_FOLLOWUP".to_owned()),
        "clone accepts its own follow-up"
    );
    assert!(
        !user_texts(&source_after_clone_write.all).contains(&"CLONE_FOLLOWUP".to_owned()),
        "clone writes do not appear in the source"
    );

    let output = Command::new(binary())
        .args(["exec", "--json", "--session", &source_id, "SOURCE_FOLLOWUP"])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "source follow-up exec succeeds: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let source_final = wait_for_session_snapshot(
        &fixture.root,
        &source_id,
        |snapshot| user_texts(&snapshot.all).contains(&"SOURCE_FOLLOWUP".to_owned()),
        "source follow-up write",
    );
    let clone_final = wait_for_session_snapshot(
        &fixture.root,
        &clone_id,
        |snapshot| user_texts(&snapshot.all).contains(&"CLONE_FOLLOWUP".to_owned()),
        "clone after source write",
    );
    assert!(
        user_texts(&source_final.all).contains(&"SOURCE_FOLLOWUP".to_owned()),
        "source accepts its own follow-up"
    );
    assert!(
        !user_texts(&clone_final.all).contains(&"SOURCE_FOLLOWUP".to_owned()),
        "source writes do not appear in the clone"
    );

    pty.write("/tree\r").unwrap();
    let tree = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Conversation Tree") && screen.contains("GAMMA_REPLY"),
        "cloned full tree overlay",
    );
    assert!(
        tree.contains("BETA_REPLY") && tree.contains("GAMMA_REPLY"),
        "cloned /tree renders both sibling branches: {tree:?}"
    );
    pty.write("\x1b").unwrap();
}

#[test]
fn clone_empty_session_creates_a_writable_listed_copy() {
    let fixture = Fixture::new("clone-empty");
    let server = MockChatServer::start(vec!["EMPTY_CLONE_REPLY"]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_sized(100, 24);
    wait_for(&mut pty, "Quick Start");
    assert!(
        session_ids(&fixture.root).is_empty(),
        "the initial empty session is not materialized yet"
    );

    pty.write("/clone\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("copied session"),
        "empty clone confirmation",
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    let ids = loop {
        let ids = session_ids(&fixture.root);
        if ids.len() == 2 {
            break ids;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "empty clone materializes source and target sessions: {ids:?}"
        );
        pty.read_for(Duration::from_millis(40));
    };
    let clone_id = ids
        .iter()
        .find(|id| id.matches('-').count() >= 2)
        .unwrap_or_else(|| panic!("clone id in {ids:?}"))
        .clone();
    let clone = wait_for_session_snapshot(
        &fixture.root,
        &clone_id,
        |snapshot| snapshot.all.is_empty(),
        "empty clone snapshot",
    );
    assert!(clone.active.is_empty(), "empty clone has no active entries");
    assert!(
        clone.metadata.parent.is_none(),
        "empty clone is a top-level session"
    );

    wait_for_screen(
        &mut pty,
        |screen| screen.contains("copied session"),
        "cloned empty session opens active before prompt",
    );
    submit_prompt(&mut pty, "EMPTY_CLONE_PROMPT", "EMPTY_CLONE_REPLY");
    let written = wait_for_session_snapshot(
        &fixture.root,
        &clone_id,
        |snapshot| user_texts(&snapshot.active) == vec!["EMPTY_CLONE_PROMPT".to_owned()],
        "empty clone accepts a prompt",
    );
    assert_eq!(
        user_texts(&written.active),
        vec!["EMPTY_CLONE_PROMPT".to_owned()],
        "cloned empty session is writable"
    );

    pty.write("/resume\r").unwrap();
    let picker = wait_for_screen(
        &mut pty,
        |screen| visible(screen).contains("showing1-2of2"),
        "resume picker listing empty source and clone",
    );
    assert!(
        visible(&picker).contains("showing1-2of2"),
        "empty source and clone are listed in /resume: {picker:?}"
    );
}

#[test]
fn clone_read_only_child_session_creates_writable_top_level_copy() {
    let fixture = Fixture::new("clone-read-only-child");
    let server = MockChatServer::start(vec![
        "WARMUP_REPLY",
        "CHILD_REPLY",
        "COMPLETION_REPLY",
        "CLONED_CHILD_REPLY",
    ]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_sized(100, 30);
    wait_for(&mut pty, "Quick Start");
    submit_prompt(&mut pty, "WARMUP_PROMPT", "WARMUP_REPLY");

    pty.write("/subtask\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("New subtask") && screen.contains("Choose Subagent"),
        "subtask agent picker",
    );
    pty.write("\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("Task Prompt"),
        "subtask task prompt",
    );
    pty.write("READ_ONLY_CHILD_TASK\r").unwrap();
    let child_id = wait_for_child_session_id(&fixture.root);
    let child_before = wait_for_session_snapshot(
        &fixture.root,
        &child_id,
        |snapshot| {
            snapshot.all.iter().any(|entry| {
                matches!(
                    lh_core::decode_entry(entry),
                    lh_core::EntryPayload::AssistantMessage(text) if text.contains("CHILD_REPLY")
                )
            }) && snapshot.all.iter().any(|entry| {
                matches!(
                    lh_core::decode_entry(entry),
                    lh_core::EntryPayload::TurnBoundary
                )
            })
        },
        "child completes its reply",
    );
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("explore") && screen.contains("completed"),
        "completed child stays in the tasks footer",
    );
    let parent_id = session_ids(&fixture.root)
        .into_iter()
        .find(|id| *id != child_id)
        .expect("parent session id");
    wait_for_screen(
        &mut pty,
        |screen| !status_line(screen).contains("running"),
        "parent idle after child completion",
    );

    pty.write("\x1b[B").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("enter expand"),
        "tasks footer focused",
    );
    pty.write("\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| {
            screen.contains("[read-only]")
                && screen.contains("esc back")
                && screen.contains("CHILD_REPLY")
        },
        "completed child opens read-only in place with return breadcrumb",
    );
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("[read-only]") && !screen.contains("esc back"),
        "esc returns from the subagent view to the parent",
    );
    pty.write("\x1b[B").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("enter expand"),
        "tasks footer focused again",
    );
    pty.write("\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("[read-only]"),
        "subagent view reopens",
    );

    let before_ids = session_ids(&fixture.root);
    write_command_once_input_settles(
        &mut pty,
        "/clone",
        |_screen| session_ids(&fixture.root) != before_ids,
        "clone session database after typing /clone",
    );
    let clone_id = wait_for_new_session_id(&fixture.root, &before_ids);
    let clone = wait_for_session_snapshot(
        &fixture.root,
        &clone_id,
        |snapshot| snapshot.all.len() == child_before.all.len(),
        "read-only child clone copy",
    );
    assert!(
        clone.metadata.parent.is_none(),
        "clone of a read-only child is a top-level session: {:?}",
        clone.metadata
    );
    assert_eq!(
        graph_signature(&clone.all),
        graph_signature(&child_before.all),
        "clone copies the child entries visible to the read-only view"
    );
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("[read-only]"),
        "copied session opens writable",
    );

    write_command_once_input_settles(
        &mut pty,
        "CLONED_CHILD_PROMPT",
        |_screen| {
            try_snapshot_session(&fixture.root, &clone_id)
                .map(|snapshot| {
                    user_texts(&snapshot.all).contains(&"CLONED_CHILD_PROMPT".to_owned())
                })
                .unwrap_or(false)
        },
        "cloned child prompt reaching the session",
    );
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("COMPLETION_REPLY") && !status_line(screen).contains("running"),
        "prompt reply",
    );
    let written = wait_for_session_snapshot(
        &fixture.root,
        &clone_id,
        |snapshot| user_texts(&snapshot.all).contains(&"CLONED_CHILD_PROMPT".to_owned()),
        "clone of a read-only child accepts a prompt",
    );
    assert!(
        user_texts(&written.all).contains(&"CLONED_CHILD_PROMPT".to_owned()),
        "cloned read-only child session is writable"
    );
    let _ = parent_id;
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
        .unwrap_or_else(|| {
            panic!("STREAM_HEAD_05 stayed pinned after more output: {after_stream:?}")
        })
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
fn config_diagnostics_orphaned_extension_keys_appear_only_when_present() {
    let fixture = Fixture::new("config-diagnostics-orphaned");
    fixture.configured_mock();
    fixture.configure_project_value("ext.ghost.flag", "true");
    let mut pty = fixture.spawn_sized(120, 35);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "Model + effort cascade");
    pty.write("\x1b[F").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| {
            screen.contains("Orphaned Extension Settings") && screen.contains("ext.ghost.flag")
        },
        "orphaned extension section appears with the stored key",
    );

    pty.write("\x1b[C").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| text_position(screen, "\u{25cf} active").is_some_and(|(x, _)| x > 24),
        "enter the diagnostics body",
    );
    pty.write("\x1b[F").unwrap();
    let selected = wait_for_screen(
        &mut pty,
        |screen| screen.contains("not declared by any loaded extension"),
        "selecting the orphaned row explains it in the callout",
    );
    assert!(
        selected.contains("ext.ghost.flag"),
        "orphaned key row is focusable: {selected:?}"
    );

    pty.write("\x12").unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    loop {
        let value = fixture.project_config_value("ext.ghost.flag");
        if value.is_none() {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "ctrl+r clears the orphaned extension key, got {value:?}"
        );
        std::thread::sleep(Duration::from_millis(30));
    }
    let cleaned = wait_for_screen(
        &mut pty,
        |screen| {
            screen.contains("Debug Log")
                && !screen.contains("Orphaned Extension Settings")
                && !screen.contains("Custom Keys")
        },
        "orphaned section disappears once the last key is cleared",
    );
    assert!(
        cleaned.contains("Max bytes"),
        "debug log settings remain after the orphaned section hides: {cleaned:?}"
    );
}

#[test]
fn config_extensions_single_page_with_inline_keys_and_callout() {
    let fixture = Fixture::new("config-extensions-flattened");
    fixture.configured_mock();
    let ext_src = fixture.root.parent().unwrap().join("mock-conf-ext");
    std::fs::create_dir_all(&ext_src).unwrap();
    std::fs::write(
        ext_src.join("extension.toml"),
        "name = \"mockconf\"
version = \"0.2.0\"
description = \"Mock extension with config keys\"
entry = \"main.lua\"
kinds = [\"tool\"]

[[config]]
name = \"flag\"
type = \"bool\"
default = \"false\"
description = \"A boolean flag\"

[[config]]
name = \"endpoint\"
type = \"string\"
default = \"\"
description = \"A string endpoint\"
",
    )
    .unwrap();
    std::fs::write(
        ext_src.join("main.lua"),
        r#"local schema = { type = "object" }
register_tool("mock_only", "Mock only", schema, function(args)
    return { scope = "web", exhaustive = false, results = {} }
end, "web_search")
"#,
    )
    .unwrap();
    let install_out = Command::new(binary())
        .args(["install", ext_src.to_str().unwrap()])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .output()
        .unwrap();
    assert!(
        install_out.status.success(),
        "install mockconf failed: {}",
        String::from_utf8_lossy(&install_out.stderr)
    );

    let mut pty = fixture.spawn_sized(120, 35);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "Model + effort cascade");
    for _ in 0..4 {
        pty.write("\t").unwrap();
    }
    let page = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Providers") && screen.contains("mockconf"),
        "extensions page with providers and tools sections",
    );
    assert!(
        page.contains("provider (mock)"),
        "provider summary row shows its role badge inline: {page:?}"
    );
    assert!(
        page.contains("flag") && page.contains("endpoint"),
        "extension config keys render inline on the same page: {page:?}"
    );

    pty.write("\x1b[C").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| text_position(screen, "● active").is_some_and(|(x, _)| x > 24),
        "right arrow to enter the extensions body",
    );
    pty.write("\x1b[B").unwrap();
    let provider = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Provider: mock (chat-completions)"),
        "provider summary row shows metadata in the callout",
    );
    assert!(
        provider.contains("mockpty"),
        "callout covers the focused provider extension: {provider:?}"
    );

    pty.write("\r").unwrap();
    let after_enter = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Provider: mock (chat-completions)"),
        "enter on a summary row keeps the same page",
    );
    let title_row = after_enter.lines().next().unwrap_or_default();
    assert!(
        !title_row.contains("mockpty") && title_row.contains("Extensions"),
        "enter never pushes a dead-end extension sub-page: {title_row:?}"
    );

    for _ in 0..2 {
        pty.write("\x1b[B").unwrap();
    }
    pty.write("\r").unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    loop {
        let value =
            fixture.project_config_value_with_keys("ext.mockconf.flag", &["ext.mockconf.flag"]);
        if value.as_deref() == Some("true") {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "inline extension bool key toggles to true, got {value:?}"
        );
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn seed_model_protocol(fixture: &Fixture, model_ref: &str, protocol: lh_core::WireProtocol) {
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        lh_core::ensure_state_tree(&fixture.root).unwrap();
        let project = lh_core::bootstrap::open_project_database(&fixture.root);
        let user = lh_core::bootstrap::open_user_database(&fixture.home);
        let store = lh_core::bootstrap::open_model_protocol_store(&project, &user);
        store
            .set(
                lh_core::WriteScope::Project,
                model_ref,
                protocol,
                lh_core::TimestampMs(1),
            )
            .await
            .unwrap();
    });
}

fn read_model_protocol(fixture: &Fixture, model_ref: &str) -> Option<String> {
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        lh_core::ensure_state_tree(&fixture.root).unwrap();
        let project = lh_core::bootstrap::open_project_database(&fixture.root);
        let user = lh_core::bootstrap::open_user_database(&fixture.home);
        let store = lh_core::bootstrap::open_model_protocol_store(&project, &user);
        store
            .resolve(model_ref)
            .await
            .unwrap()
            .map(|(protocol, _)| protocol.as_str().to_owned())
    })
}

#[test]
fn config_model_protocol_override_steps_and_picks_inline() {
    let fixture = Fixture::new("config-model-protocol-inline");
    fixture.configured_mock();
    seed_model_protocol(&fixture, "mock/m1", lh_core::WireProtocol::ChatCompletions);
    let mut pty = fixture.spawn_sized(120, 35);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "Model + effort cascade");
    pty.write("\x1b[C").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| text_position(screen, "\u{25cf} active").is_some_and(|(x, _)| x > 24),
        "enter the models body",
    );
    pty.write("\x1b[F").unwrap();
    pty.write("\x1b[A").unwrap();
    let row = wait_for_screen(
        &mut pty,
        |screen| screen.contains("\u{2039} chat-completions \u{25be} \u{203a}"),
        "override row renders inline chevron cues",
    );
    assert!(
        row.contains("mock/m1"),
        "the seeded override row is visible: {row:?}"
    );

    pty.write("\x1b[C").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("\u{2039} responses \u{25be} \u{203a}"),
        "right arrow steps the override inline",
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    loop {
        if read_model_protocol(&fixture, "mock/m1").as_deref() == Some("responses") {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "stepping writes responses to the protocol store, got {:?}",
            read_model_protocol(&fixture, "mock/m1")
        );
        std::thread::sleep(Duration::from_millis(30));
    }

    pty.write("\r").unwrap();
    let dropdown = wait_for_screen(
        &mut pty,
        |screen| screen.contains("\u{2713} responses") && screen.contains("gemini"),
        "enter opens the inline dropdown with every wire protocol",
    );
    assert!(
        dropdown.contains("auto") && dropdown.contains("messages"),
        "inline dropdown lists auto plus every explicit protocol: {dropdown:?}"
    );
    pty.write("\x1b[B\x1b[B\r").unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    loop {
        if read_model_protocol(&fixture, "mock/m1").as_deref() == Some("gemini") {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "dropdown selection writes gemini to the protocol store, got {:?}",
            read_model_protocol(&fixture, "mock/m1")
        );
        std::thread::sleep(Duration::from_millis(30));
    }

    for _ in 0..4 {
        pty.write("\x1b[D").unwrap();
        std::thread::sleep(Duration::from_millis(60));
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    loop {
        if read_model_protocol(&fixture, "mock/m1").is_none() {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "stepping down to auto clears the override, got {:?}",
            read_model_protocol(&fixture, "mock/m1")
        );
        std::thread::sleep(Duration::from_millis(30));
    }
    pty.read_for(Duration::from_millis(300));
    let settled = pty.screen_text();
    assert!(
        !settled.contains("\u{2039} gemini \u{25be}"),
        "the cleared override row no longer shows a stepped value: {settled:?}"
    );
}

#[test]
fn config_split_rail_focus_preview_and_home_end_navigation() {
    let fixture = Fixture::new("config-split-rail-navigation");
    fixture.configured_mock();
    let mut pty = fixture.spawn_sized(120, 35);
    wait_for(&mut pty, "Quick Start");

    pty.write("/config\r").unwrap();
    let opened = wait_for(&mut pty, "Model + effort cascade");
    assert!(
        !opened.contains("Permission mode, saved grants, trust"),
        "initial rail preview stays on the models page: {opened:?}"
    );

    pty.write("\x1b[B").unwrap();
    wait_for(&mut pty, "Permission mode, saved grants, trust");

    pty.write("\x1b[C").unwrap();
    wait_for(&mut pty, "manual asks every mutation");

    pty.write("\x1b[D").unwrap();
    wait_for(&mut pty, "Permission mode, saved grants, trust");

    pty.write("\x1b[F").unwrap();
    wait_for(&mut pty, "Session debug log rotation");
    pty.write("\x1b[H").unwrap();
    wait_for(&mut pty, "Model + effort cascade");

    pty.write("\x1b[C").unwrap();
    wait_for(&mut pty, "This is your primary model.");
    pty.write("\x1b[F").unwrap();
    wait_for(
        &mut pty,
        "Override the wire protocol for a specific provider/model reference",
    );
    pty.write("\x1b[H").unwrap();
    wait_for(&mut pty, "This is your primary model.");
}

#[test]
fn table_cjk_mouse_copy_matches_visual_selection_exactly() {
    let fixture = Fixture::new("table-cjk-copy");
    let table_reply = concat!(
        "| Cell | X |\n",
        "| --- | --- |\n",
        "| **pre** 词，解决\u{201c}节省代币 vs 验证输出\u{201d} tail | x |"
    );
    let server = MockChatServer::start(vec![table_reply]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_sized(90, 24);
    wait_for(&mut pty, "Quick Start");

    pty.write("SHOW_TABLE\r").unwrap();
    let screen = wait_for_screen(
        &mut pty,
        |screen| screen.contains('解') && !status_line(screen).contains("running"),
        "table with cjk content rendered",
    );
    let target = "解决\u{201c}节省代币 vs 验证输出\u{201d}";
    let (start_x, end_x, row) = screen
        .lines()
        .enumerate()
        .find_map(|(line_row, line)| {
            let chars: Vec<char> = line.chars().collect();
            let start = chars.iter().position(|ch| *ch == '解')?;
            let end = chars[start..]
                .iter()
                .position(|ch| *ch == '\u{201d}')
                .map(|rel| start + rel)?;
            Some((start + 1, end + 2, line_row + 1))
        })
        .unwrap_or_else(|| panic!("target start visible: {screen:?}"));
    let _ = pty.take_osc52_payloads();
    mouse_drag(&mut pty, start_x, row, end_x, row);
    let copied = take_copied_text(&mut pty);
    assert_eq!(
        copied, target,
        "table cjk copy matches the visual selection exactly"
    );
}

#[test]
fn paragraph_combining_marks_do_not_shift_mouse_copy() {
    let fixture = Fixture::new("combining-copy");
    let server = MockChatServer::start(vec!["pre cafe\u{301} latte post"]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_sized(80, 24);
    wait_for(&mut pty, "Quick Start");

    pty.write("SHOW_COMBINING\r").unwrap();
    let screen = wait_for_screen(
        &mut pty,
        |screen| screen.contains("latte") && !status_line(screen).contains("running"),
        "paragraph with combining mark rendered",
    );
    let target = "latte";
    let (start_x, row) = screen
        .lines()
        .enumerate()
        .find_map(|(line_row, line)| {
            line.find("latte")
                .map(|byte| (UnicodeWidthStr::width(&line[..byte]) + 1, line_row + 1))
        })
        .unwrap_or_else(|| panic!("target visible: {screen:?}"));
    let target_width = UnicodeWidthStr::width(target);
    let _ = pty.take_osc52_payloads();
    mouse_drag(&mut pty, start_x, row, start_x + target_width, row);
    let copied = take_copied_text(&mut pty);
    assert_eq!(
        copied, target,
        "copy after a combining mark stays aligned to the visual selection"
    );

    let target_with_mark = "cafe\u{301}";
    let (mark_x, mark_row) = screen
        .lines()
        .enumerate()
        .find_map(|(line_row, line)| {
            line.find("cafe")
                .map(|byte| (UnicodeWidthStr::width(&line[..byte]) + 1, line_row + 1))
        })
        .unwrap_or_else(|| panic!("combining word visible: {screen:?}"));
    let mark_width = UnicodeWidthStr::width("cafe");
    let _ = pty.take_osc52_payloads();
    mouse_drag(&mut pty, mark_x, mark_row, mark_x + mark_width, mark_row);
    let copied = take_copied_text(&mut pty);
    assert_eq!(
        copied, target_with_mark,
        "copying a word includes its trailing combining mark"
    );
}

#[test]
fn markdown_table_wraps_long_cells_without_ellipsis_truncation() {
    let fixture = Fixture::new("markdown-table-wrap");
    let table_reply = concat!(
        "| Col | Details |\n",
        "| --- | --- |\n",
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
    let table_lines: Vec<&str> = screen.lines().filter(|line| line.contains('│')).collect();
    assert!(
        table_lines.len() >= 3,
        "long cell wraps across multiple table rows: {table_lines:?}"
    );
    assert!(
        table_lines.iter().all(|line| !line.contains('…')),
        "table cells do not truncate with ellipsis: {table_lines:?}"
    );
}

#[test]
fn streaming_markdown_multibyte_boundaries_do_not_crash() {
    let fixture = Fixture::new("unicode-markdown-crash");
    let server = MockChatServer::start(vec!["— leading ✓  😀 `code`—tail **bold**→end"]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");

    pty.write("UNICODE_MARKDOWN\r").unwrap();
    let rendered = wait_for_screen(
        &mut pty,
        |screen| {
            screen.contains("— leading")
                && screen.contains("✓")
                && screen.contains("")
                && screen.contains("😀")
                && screen.contains("code")
                && screen.contains("—tail")
                && screen.contains("bold")
                && screen.contains("→end")
                && !status_line(screen).contains("running")
        },
        "unicode markdown reply rendered without crashing",
    );
    assert!(
        rendered.contains("— leading") && rendered.contains("→end"),
        "unicode markdown missing: {rendered:?}"
    );
}

#[test]
fn running_foreground_bash_shows_ctrl_b_hint_and_backgrounding_clears_it() {
    let fixture = Fixture::new("ctrl-b-hint");
    let server = MockChatServer::start_tool_then_text(
        "call-sleep",
        "bash",
        serde_json::json!({ "command": "sleep 30" }),
        "SLEEP_BACKGROUNDED_DONE",
    );
    fixture.configured_mock_server(&server.base_url());
    fixture.configure_project_value("approval.mode", "yolo");
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");

    pty.write("START_SLEEP\r").unwrap();
    let hinted = wait_for_screen(
        &mut pty,
        |screen| screen.contains("ctrl+b bg") && status_line(screen).contains("running"),
        "ctrl+b backgrounding hint while bash is running",
    );
    assert!(
        status_line(&hinted).contains("ctrl+b bg") || hinted.matches("ctrl+b bg").count() >= 1,
        "ctrl+b hint missing from status or running tool row: {hinted:?}"
    );

    std::thread::sleep(Duration::from_millis(250));
    pty.write("\x02").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| {
            screen.contains("SLEEP_BACKGROUNDED_DONE")
                && screen
                    .lines()
                    .any(|line| line.contains("yolo · m1") && !line.contains("running"))
                && !screen.contains("ctrl+b bg")
        },
        "ctrl+b backgrounds the command and clears the hint",
    );
}

fn mouse_move(pty: &mut Pty, x: usize, y: usize) {
    pty.write(&format!("\x1b[<35;{x};{y}M")).unwrap();
}

#[test]
fn hover_highlight_tracks_content_span_and_skips_composer() {
    use common::pty::CellBg;

    let fixture = Fixture::new("hover-highlight");
    let server = MockChatServer::start_tool_then_text(
        "call-hover",
        "bash",
        serde_json::json!({ "command": "echo hover-output-marker" }),
        "HOVER_REPLY_DONE",
    );
    fixture.configured_mock_server(&server.base_url());
    fixture.configure_project_value("approval.mode", "yolo");
    let mut pty = fixture.spawn();
    wait_for(&mut pty, "Quick Start");

    pty.write("RUN_HOVER_ECHO\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("HOVER_REPLY_DONE") && !status_line(screen).contains("running"),
        "hover fixture reply completed",
    );
    let _ = pty.read_for(Duration::from_millis(300));

    let screen = pty.screen_text();
    let lines: Vec<&str> = screen.lines().collect();
    let row = lines
        .iter()
        .position(|line| line.contains("bash echo hover-output-marker"))
        .unwrap_or_else(|| panic!("tool row visible: {screen:?}"));
    let content: Vec<char> = lines[row].chars().collect();
    let visible: Vec<usize> = content
        .iter()
        .enumerate()
        .filter_map(|(index, ch)| (!ch.is_whitespace()).then_some(index))
        .collect();
    assert!(
        !visible.is_empty(),
        "tool row has visible content: {screen:?}"
    );
    let first = visible[0];
    let last = *visible.last().unwrap();

    mouse_move(&mut pty, first + 3, row + 1);
    let _ = pty.read_for(Duration::from_millis(450));

    let expected = Some(CellBg::Indexed(238));
    let styles = pty.row_style(row);
    assert!(
        styles.len() > last,
        "style grid covers tool row: {screen:?}"
    );
    let missing: Vec<usize> = (first..=last)
        .filter(|col| styles[*col].0 != expected)
        .collect();
    assert!(
        missing.is_empty(),
        "hover highlight chopped inside columns {first}..={last}: missing {missing:?} row {:?}",
        lines[row]
    );
    let trailing: Vec<usize> = (last + 1..styles.len())
        .filter(|col| styles[*col].0 == expected)
        .collect();
    assert!(
        trailing.is_empty(),
        "hover highlight spilled past content end {last}: trailing {trailing:?} row {:?}",
        lines[row]
    );
    let underlined: Vec<usize> = (first..=last).filter(|col| styles[*col].1).collect();
    assert!(
        underlined.is_empty(),
        "hover highlight must not underline: columns {underlined:?}"
    );

    let composer_row = lines
        .iter()
        .enumerate()
        .rev()
        .find(|(_, line)| line.trim_start().starts_with('\u{25b6}') || line.trim().is_empty())
        .map(|(index, _)| index)
        .unwrap_or(lines.len() - 2);
    mouse_move(&mut pty, 4, composer_row + 1);
    let _ = pty.read_for(Duration::from_millis(450));
    let composer_styles = pty.row_style(composer_row);
    let highlighted_in_composer: Vec<usize> = composer_styles
        .iter()
        .enumerate()
        .filter_map(|(index, (bg, _))| (*bg == expected).then_some(index))
        .collect();
    assert!(
        highlighted_in_composer.is_empty(),
        "composer must not paint hover highlight: columns {highlighted_in_composer:?}"
    );
    let tool_styles_after = pty.row_style(row);
    let still_highlighted: Vec<usize> = (first..=last)
        .filter(|col| tool_styles_after[*col].0 == expected)
        .collect();
    assert!(
        still_highlighted.is_empty(),
        "tool row highlight must clear after moving to composer: columns {still_highlighted:?}"
    );
}
