#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::Pty;
use serde_json::{Value, json};
use unicode_width::UnicodeWidthStr;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

fn binary() -> &'static str {
    lh_e2e::lh_bin()
}

struct Fixture {
    base: PathBuf,
    root: PathBuf,
    home: PathBuf,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "lh-pty-question-{tag}-{}-{time}-{serial}",
            std::process::id()
        ));
        let root = base.join("project");
        let home = base.join("home");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(root.join("AGENTS.md"), "# test\n").unwrap();
        Self { base, root, home }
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

    fn configure_server(&self, base_url: &str) {
        self.suppress_official_extensions();
        let ext_src = self.base.join("mock-provider-ext");
        std::fs::create_dir_all(&ext_src).unwrap();
        std::fs::write(
            ext_src.join("extension.toml"),
            format!(
                "name = \"mockquestion\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n\n[provider]\nid = \"mock\"\nbase_url = \"{base_url}\"\nformat = \"chat-completions\"\n[provider.auth]\nkind = \"none\"\n[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\n"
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
            "install mock provider failed: {}",
            String::from_utf8_lossy(&install_out.stderr)
        );
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            lh_core::api::project_state::ensure_state_tree(&self.root).unwrap();
            let project = lh_core::bootstrap::open_project_database(&self.root);
            let user = lh_core::bootstrap::open_user_database(&self.home);
            let mut writer =
                lh_core::bootstrap::open_configuration_writer(project, user, Vec::new())
                    .await
                    .unwrap();
            writer
                .set(
                    "model",
                    "mock/m1",
                    lh_core::api::config::WriteScope::Project,
                    lh_core::api::storage::TimestampMs(1),
                )
                .await
                .unwrap();
        });
    }

    fn spawn_with_prompt(&self, prompt: &str, cols: u16, rows: u16) -> Pty {
        Pty::spawn_sized(
            binary(),
            &[prompt],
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
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn wait_for(pty: &mut Pty, needle: &str) -> String {
    pty.wait_for_screen(
        |screen| screen.contains(needle),
        needle,
        Duration::from_secs(6),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    pty.screen_text()
}

fn wait_for_screen(pty: &mut Pty, predicate: impl Fn(&str) -> bool, description: &str) -> String {
    pty.wait_for_screen(predicate, description, Duration::from_secs(6))
        .unwrap_or_else(|error| panic!("{error}"));
    pty.screen_text()
}

fn text_position(screen: &str, needle: &str) -> Option<(usize, usize)> {
    screen.lines().enumerate().find_map(|(row, line)| {
        line.find(needle)
            .map(|byte| (UnicodeWidthStr::width(&line[..byte]) + 1, row + 1))
    })
}

fn mouse_click(pty: &mut Pty, x: usize, y: usize) {
    pty.write(&format!("\x1b[<0;{x};{y}M")).unwrap();
    pty.write(&format!("\x1b[<0;{x};{y}m")).unwrap();
}

fn tool_messages(request: &Value) -> Vec<(String, String)> {
    request["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|message| message["role"] == "tool")
        .map(|message| {
            (
                message["tool_call_id"].as_str().unwrap_or("").to_owned(),
                message["content"].as_str().unwrap_or("").to_owned(),
            )
        })
        .collect()
}

#[test]
fn tui_ask_prompts_options_with_descriptions_and_returns_selected_label() {
    let fixture = Fixture::new("options");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "ask_opts_1".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                        "questions": [
                                    {
                                                "question": "Proceed with the next release step?",
                                                "allow_freeform": true,
                                                "options": [
                                                            {
                                                                        "label": "Proceed - resume closure",
                                                                        "description": "Verify release evidence and update docs."
                                                            },
                                                            {
                                                                        "label": "Narrow scope - docs sync",
                                                                        "description": "Reconcile README and AGENTS only."
                                                            },
                                                            {
                                                                        "label": "Choose another task",
                                                                        "description": "Pick a different milestone row."
                                                            }
                                                ]
                                    }
                        ]
            }),
        },
        MockTurnReply::Text {
            text: "Confirmed narrow scope.".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.configure_server(&server.base_url());

    let mut pty = fixture.spawn_with_prompt("Pick a deployment plan", 100, 36);
    let screen = wait_for_screen(
        &mut pty,
        |text| {
            text.contains("Proceed with the next release step?")
                && text.contains("Verify release evidence and update docs.")
        },
        "question dock renders first option description",
    );
    assert!(
        screen.contains("question"),
        "question dock header renders: {screen:?}"
    );
    assert!(
        screen.contains("Proceed - resume closure")
            && screen.contains("Verify release evidence and update docs."),
        "first option label and description render: {screen:?}"
    );
    assert!(
        screen.contains("Narrow scope - docs sync")
            && screen.contains("Reconcile README and AGENTS only."),
        "second option label and description render: {screen:?}"
    );
    assert!(
        screen.contains("esc cancel"),
        "cancel action hint remains visible at 80 cols: {screen:?}"
    );
    assert_eq!(
        server.request_count(),
        1,
        "ask tool must pause and wait for TUI input instead of failing with needs_input"
    );

    wait_for_screen(
        &mut pty,
        |text| text.contains("Proceed with the next release step?") && !text.contains("review…"),
        "question grace period expires",
    );
    pty.write("\x1b[B\x1b[B\x1b[B").unwrap();
    let scrolled = wait_for(&mut pty, "Other (type custom answer)");
    assert!(
        scrolled.contains("Pick a different milestone row."),
        "auto-scroll reveals lower options and custom other choice: {scrolled:?}"
    );
    pty.write("\x1b[A\x1b[A").unwrap();
    pty.write("\r").unwrap();

    let final_screen = wait_for(&mut pty, "Confirmed narrow scope.");
    assert!(
        !final_screen.contains("Your Answer"),
        "question dock closes after submitting answer: {final_screen:?}"
    );

    let requests = server.recorded_json_requests();
    assert_eq!(
        requests.len(),
        2,
        "expected initial turn + post-answer turn"
    );
    let tools = tool_messages(&requests[1]);
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].0, "ask_opts_1");
    assert!(
        tools[0].1.contains("Narrow scope - docs sync"),
        "model received selected option label: {:?}",
        tools[0].1
    );
    assert!(
        !tools[0].1.contains("needs_input") && !tools[0].1.contains("rejected"),
        "ask tool result must not be rejected: {:?}",
        tools[0].1
    );

    let sessions_dir = lh_core::api::project_state::sessions_directory(&fixture.root);
    let debug_logs: Vec<PathBuf> = std::fs::read_dir(&sessions_dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path().join("debug.jsonl"))
        .filter(|path| path.is_file())
        .collect();
    assert!(
        !debug_logs.is_empty(),
        "session debug log exists under {}",
        sessions_dir.display()
    );
    let debug_text = std::fs::read_to_string(&debug_logs[0]).unwrap();
    assert!(
        debug_text.contains("\"tool_name\":\"ask\"")
            && debug_text.contains("\"outcome\":\"completed\""),
        "debug log records completed ask tool call: {debug_text:?}"
    );
    assert!(
        !debug_text.contains("\"outcome\":\"rejected\""),
        "debug log must not record rejected ask tool call: {debug_text:?}"
    );
}

#[test]
fn tui_ask_supports_custom_other_answer_and_freeform_only_prompts() {
    let fixture = Fixture::new("freeform");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "ask_custom_1".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                        "questions": [
                                    {
                                                "question": "Which rollout strategy?",
                                                "allow_freeform": true,
                                                "options": [
                                                            {
                                                                        "label": "Canary"
                                                            },
                                                            {
                                                                        "label": "Full rollout"
                                                            }
                                                ]
                                    }
                        ]
            }),
        },
        MockTurnReply::ToolCall {
            call_id: "ask_freeform_2".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                        "questions": [
                                    {
                                                "question": "Enter the target release tag"
                                    }
                        ]
            }),
        },
        MockTurnReply::Text {
            text: "All answers received.".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.configure_server(&server.base_url());

    let mut pty = fixture.spawn_with_prompt("Start rollout", 100, 32);
    let prompt_screen = wait_for_screen(
        &mut pty,
        |text| {
            text.contains("Which rollout strategy?") && text.contains("Other (type custom answer)")
        },
        "question dock renders custom other option",
    );
    assert!(
        prompt_screen.contains("Other (type custom answer)"),
        "custom option shown: {prompt_screen:?}"
    );

    pty.write("\x1b[F\r").unwrap();
    let editing = wait_for(&mut pty, "Your Answer");
    assert!(
        editing.contains("type your answer..."),
        "freeform input shows placeholder: {editing:?}"
    );

    pty.write("\r").unwrap();
    let empty_warn = wait_for(&mut pty, "enter an answer before submitting");
    assert!(
        empty_warn.contains("Your Answer"),
        "empty submit keeps dock open: {empty_warn:?}"
    );
    assert_eq!(server.request_count(), 1);

    pty.write("\x1b").unwrap();
    let back_to_opts = wait_for_screen(
        &mut pty,
        |text| text.contains("Which rollout strategy?") && !text.contains("Your Answer"),
        "esc returns from custom input to option list",
    );
    assert!(back_to_opts.contains("Canary"));
    assert_eq!(server.request_count(), 1);

    pty.write("\x1b[F\r").unwrap();
    wait_for(&mut pty, "Your Answer");
    pty.write("custom staging rollout\r").unwrap();

    let second = wait_for_screen(
        &mut pty,
        |text| text.contains("Enter the target release tag") && text.contains("Your Answer"),
        "freeform-only question dock opens in input mode",
    );
    assert!(
        second.contains("Your Answer"),
        "freeform-only ask opens directly in input mode: {second:?}"
    );
    pty.write("v1.2.3\r").unwrap();

    wait_for(&mut pty, "All answers received.");

    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 3);
    let tools = tool_messages(&requests[2]);
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0].0, "ask_custom_1");
    assert!(
        tools[0].1.contains("custom staging rollout"),
        "first ask received custom freeform answer: {:?}",
        tools[0].1
    );
    assert_eq!(tools[1].0, "ask_freeform_2");
    assert!(
        tools[1].1.contains("v1.2.3"),
        "second ask received freeform-only answer: {:?}",
        tools[1].1
    );
}

#[test]
fn tui_ask_supports_mouse_click_quick_digit_and_esc_cancel() {
    let fixture = Fixture::new("interactions");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "ask_click_1".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                        "questions": [
                                    {
                                                "question": "Pick option by click",
                                                "options": [
                                                            {
                                                                        "label": "Alpha choice"
                                                            },
                                                            {
                                                                        "label": "Beta choice"
                                                            }
                                                ],
                                                "allow_freeform": false
                                    }
                        ]
            }),
        },
        MockTurnReply::ToolCall {
            call_id: "ask_digit_2".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                        "questions": [
                                    {
                                                "question": "Pick option by digit",
                                                "options": [
                                                            {
                                                                        "label": "First item"
                                                            },
                                                            {
                                                                        "label": "Second item"
                                                            }
                                                ],
                                                "allow_freeform": false
                                    }
                        ]
            }),
        },
        MockTurnReply::ToolCall {
            call_id: "ask_cancel_3".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                        "questions": [
                                    {
                                                "question": "Cancel this question",
                                                "options": [
                                                            {
                                                                        "label": "Continue"
                                                            },
                                                            {
                                                                        "label": "Stop"
                                                            }
                                                ],
                                                "allow_freeform": false
                                    }
                        ]
            }),
        },
        MockTurnReply::Text {
            text: "Flow complete.".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.configure_server(&server.base_url());

    let mut pty = fixture.spawn_with_prompt("Run interaction sequence", 100, 32);
    let first = wait_for_screen(
        &mut pty,
        |text| text.contains("Beta choice") && !text.contains("review…"),
        "first question visible past grace",
    );
    assert!(
        !first.contains("Other (type custom answer)"),
        "allow_freeform false omits custom other option: {first:?}"
    );
    let (click_x, click_y) =
        text_position(&first, "Beta choice").expect("Beta choice coordinates on screen");
    mouse_click(&mut pty, click_x, click_y);

    wait_for_screen(
        &mut pty,
        |text| text.contains("Second item") && !text.contains("review…"),
        "second question visible past grace",
    );
    pty.write("2").unwrap();

    wait_for_screen(
        &mut pty,
        |text| text.contains("Cancel this question") && text.contains("Continue"),
        "third question dock renders options",
    );
    pty.write("\x1b").unwrap();

    wait_for(&mut pty, "Flow complete.");

    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 4);
    let tools = tool_messages(&requests[3]);
    assert_eq!(tools.len(), 3);
    assert_eq!(tools[0].0, "ask_click_1");
    assert!(
        tools[0].1.contains("Beta choice"),
        "mouse click selected Beta choice: {:?}",
        tools[0].1
    );
    assert_eq!(tools[1].0, "ask_digit_2");
    assert!(
        tools[1].1.contains("Second item"),
        "digit 2 selected Second item: {:?}",
        tools[1].1
    );
    assert_eq!(tools[2].0, "ask_cancel_3");
    assert!(
        tools[2].1.contains("the question was cancelled"),
        "esc cancelled third question cleanly: {:?}",
        tools[2].1
    );
    assert!(
        !tools[2].1.contains("needs_input"),
        "cancelled question must not report needs_input: {:?}",
        tools[2].1
    );
}

#[test]
fn tui_ask_supports_bracketed_paste_and_ctrl_c_cancel() {
    let fixture = Fixture::new("paste-interrupt");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "ask_paste_1".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                        "questions": [
                                    {
                                                "question": "Provide deployment notes or pick a preset.",
                                                "allow_freeform": true,
                                                "options": [
                                                            {
                                                                        "label": "Use default notes"
                                                            },
                                                            {
                                                                        "label": "Skip notes"
                                                            }
                                                ]
                                    }
                        ]
            }),
        },
        MockTurnReply::ToolCall {
            call_id: "ask_interrupt_2".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                        "questions": [
                                    {
                                                "question": "Interrupt this prompt with Ctrl+C?"
                                    }
                        ]
            }),
        },
        MockTurnReply::Text {
            text: "Paste and interrupt handled.".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.configure_server(&server.base_url());

    let mut pty = fixture.spawn_with_prompt("Run paste and interrupt", 100, 32);
    wait_for_screen(
        &mut pty,
        |text| {
            text.contains("Provide deployment notes or pick a preset.")
                && text.contains("Use default notes")
        },
        "paste question dock renders options",
    );
    pty.write("\x1b[200~ship after green ci\x1b[201~").unwrap();
    wait_for(&mut pty, "ship after green ci");
    pty.write("\r").unwrap();

    wait_for_screen(
        &mut pty,
        |text| {
            text.contains("Interrupt this prompt with Ctrl+C?")
                && text.contains("type your answer...")
        },
        "ctrl+c question dock opens in input mode",
    );
    pty.write("\x03").unwrap();

    wait_for(&mut pty, "Paste and interrupt handled.");

    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 3);
    let tools = tool_messages(&requests[2]);
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0].0, "ask_paste_1");
    assert!(
        tools[0].1.contains("ship after green ci"),
        "bracketed paste auto-entered freeform mode and submitted: {:?}",
        tools[0].1
    );
    assert_eq!(tools[1].0, "ask_interrupt_2");
    assert!(
        tools[1].1.contains("the question was cancelled"),
        "ctrl+c cancelled freeform question cleanly: {:?}",
        tools[1].1
    );
}

#[test]
fn tui_ask_single_select_supports_note_via_n_key() {
    let fixture = Fixture::new("single-note");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "ask_note_1".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                        "questions": [
                                    {
                                                "question": "How should we proceed with the refactor?",
                                                "options": [
                                                            {
                                                                        "label": "Keep current"
                                                            },
                                                            {
                                                                        "label": "Refactor module"
                                                            }
                                                ],
                                                "allow_freeform": false
                                    }
                        ]
            }),
        },
        MockTurnReply::Text {
            text: "Noted and refactoring.".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.configure_server(&server.base_url());

    let mut pty = fixture.spawn_with_prompt("Review refactor plan", 100, 32);
    let initial = wait_for_screen(
        &mut pty,
        |text| text.contains("How should we proceed with the refactor?") && text.contains("n note"),
        "single-select question dock renders action bar",
    );
    assert!(
        initial.contains("n note"),
        "single-select action bar advertises n note: {initial:?}"
    );

    pty.write("n").unwrap();
    let note_open = wait_for(&mut pty, "Note (optional)");
    assert!(
        note_open.contains("add a note for the agent..."),
        "note box displays placeholder: {note_open:?}"
    );
    assert!(
        note_open.contains("enter done"),
        "note mode action bar shows enter done: {note_open:?}"
    );

    pty.write("keep public API stable\r").unwrap();
    let with_note = wait_for(&mut pty, "Note: keep public API stable (n to edit)");
    assert!(
        with_note.contains("n edit note"),
        "action bar updates to n edit note after saving note: {with_note:?}"
    );
    assert_eq!(server.request_count(), 1);

    wait_for_screen(
        &mut pty,
        |text| text.contains("Refactor module") && !text.contains("review…"),
        "grace period expires",
    );
    pty.write("\x1b[B").unwrap();
    pty.write("\r").unwrap();

    wait_for(&mut pty, "Noted and refactoring.");

    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 2);
    let tools = tool_messages(&requests[1]);
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].0, "ask_note_1");
    assert!(
        tools[0]
            .1
            .contains("Refactor module\nNote: keep public API stable"),
        "single-select reply includes selected label and note: {:?}",
        tools[0].1
    );
}

#[test]
fn tui_ask_multi_select_supports_toggles_custom_other_notes_and_validation() {
    let fixture = Fixture::new("multi-select");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "ask_invalid_multi".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                        "questions": [
                                    {
                                                "question": "Invalid empty multi?",
                                                "allow_multiple": true
                                    }
                        ]
            }),
        },
        MockTurnReply::ToolCall {
            call_id: "ask_multi_1".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                        "questions": [
                                    {
                                                "question": "Which checks should run?",
                                                "options": [
                                                            {
                                                                        "label": "Lint"
                                                            },
                                                            {
                                                                        "label": "Unit checks"
                                                            },
                                                            {
                                                                        "label": "Docs sync"
                                                            }
                                                ],
                                                "allow_multiple": true,
                                                "allow_freeform": true
                                    }
                        ]
            }),
        },
        MockTurnReply::Text {
            text: "Checks scheduled.".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.configure_server(&server.base_url());

    let mut pty = fixture.spawn_with_prompt("Configure release checks", 100, 32);
    let multi = wait_for_screen(
        &mut pty,
        |text| text.contains("select multiple") && text.contains("0 selected"),
        "multi-select question visible",
    );
    assert!(
        multi.contains("space/enter toggle") && multi.contains("n note"),
        "multi-select action bar hints render: {multi:?}"
    );

    pty.write("\r").unwrap();
    let toggled_on = wait_for(&mut pty, "1 selected");
    assert!(
        toggled_on.contains("[x] [1] Lint"),
        "enter on a choice toggles it on without submitting: {toggled_on:?}"
    );
    assert_eq!(server.request_count(), 2);

    pty.write("\r").unwrap();
    let toggled_off = wait_for(&mut pty, "0 selected");
    assert!(
        toggled_off.contains("[ ] [1] Lint"),
        "enter on the same choice toggles it back off: {toggled_off:?}"
    );

    pty.write("\x1b[B\x1b[B\x1b[B\x1b[B").unwrap();
    let on_next = wait_for(&mut pty, "▸ [ Next → ]");
    assert!(
        on_next.contains("▸ [ Next → ]"),
        "down moves focus to bottom Next button: {on_next:?}"
    );
    pty.write("\r").unwrap();
    wait_for(
        &mut pty,
        "select at least one option (space or enter to toggle)",
    );
    assert_eq!(server.request_count(), 2);

    pty.write("\x1b[B").unwrap();
    pty.write(" ").unwrap();
    let one_selected = wait_for(&mut pty, "1 selected");
    assert!(
        one_selected.contains("[x] [1] Lint"),
        "space toggles first option checkbox: {one_selected:?}"
    );

    let (click_x, click_y) =
        text_position(&one_selected, "Docs sync").expect("Docs sync coordinates on screen");
    mouse_click(&mut pty, click_x, click_y);
    let two_selected = wait_for(&mut pty, "2 selected");
    assert!(
        two_selected.contains("[x] [3] Docs sync"),
        "mouse click toggles third option without submitting: {two_selected:?}"
    );

    pty.write("\x1b[B\r").unwrap();
    wait_for(&mut pty, "Your Answer");
    pty.write("Release notes\r").unwrap();
    let three_selected = wait_for(&mut pty, "Other: Release notes");
    assert!(
        three_selected.contains("3 selected"),
        "custom other item joins multi-select choices: {three_selected:?}"
    );

    pty.write("n").unwrap();
    wait_for(&mut pty, "Note (optional)");
    pty.write("run in CI only\r").unwrap();
    let with_note = wait_for(&mut pty, "Note: run in CI only (n to edit)");
    assert!(with_note.contains("n edit note"));

    pty.write("\x1b[B").unwrap();
    wait_for(&mut pty, "▸ [ Next → ]");
    pty.write("\r").unwrap();

    let review = wait_for_screen(
        &mut pty,
        |text| text.contains("Review your answers") && !text.contains("review…"),
        "review screen visible past grace",
    );
    assert!(
        review.contains("Submit answers")
            && review.contains("Lint")
            && review.contains("run in CI only"),
        "review screen summarizes multi-select answers and note: {review:?}"
    );
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Checks scheduled.");

    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 3);
    let tools = tool_messages(&requests[2]);
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0].0, "ask_invalid_multi");
    assert!(
        tools[0]
            .1
            .contains("options must not be empty when allow_multiple is true"),
        "allow_multiple without options is rejected with clear reason: {:?}",
        tools[0].1
    );
    assert_eq!(tools[1].0, "ask_multi_1");
    assert!(
        tools[1]
            .1
            .contains("- Lint\n- Docs sync\n- Release notes\nNote: run in CI only"),
        "multi-select reply includes checked options, custom item, and note: {:?}",
        tools[1].1
    );
}

#[test]
fn tui_ask_multi_question_batch_tabs_notes_and_review_submit() {
    let fixture = Fixture::new("multi-question");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "ask_batch_1".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                        "questions": [
                                    {
                                                "header": "Auth",
                                                "question": "Which auth method?",
                                                "options": [
                                                            {
                                                                        "label": "OAuth 2.0 (Recommended)"
                                                            },
                                                            {
                                                                        "label": "API keys"
                                                            }
                                                ],
                                                "allow_freeform": false
                                    },
                                    {
                                                "header": "Checks",
                                                "question": "Which checks to enable?",
                                                "options": [
                                                            {
                                                                        "label": "Lint"
                                                            },
                                                            {
                                                                        "label": "Tests"
                                                            }
                                                ],
                                                "allow_multiple": true,
                                                "allow_freeform": false
                                    }
                        ]
            }),
        },
        MockTurnReply::Text {
            text: "Batch configuration saved.".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.configure_server(&server.base_url());

    let mut pty = fixture.spawn_with_prompt("Configure auth and checks", 100, 32);
    let q1 = wait_for_screen(
        &mut pty,
        |text| {
            text.contains("Which auth method?")
                && text.contains("□ Auth")
                && text.contains("□ Checks")
        },
        "multi-question dock renders tab bar",
    );
    assert!(
        q1.contains("□ Auth") && q1.contains("□ Checks") && q1.contains("✓ Submit"),
        "multi-question tab bar renders: {q1:?}"
    );

    pty.write("\t").unwrap();
    wait_for(&mut pty, "Which checks to enable?");
    pty.write("\x1b[Z").unwrap();
    wait_for(&mut pty, "Which auth method?");
    pty.write("\x1b[C").unwrap();

    pty.write("n").unwrap();
    wait_for(&mut pty, "Note (optional)");
    pty.write("\tprefer PKCE").unwrap();
    let editing = wait_for_screen(
        &mut pty,
        |text| text.contains("Note (optional)") && text.contains("prefer PKCE"),
        "Tab keeps the note editor active",
    );
    assert!(editing.contains("Which auth method?"));
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Note: prefer PKCE (n to edit)");

    pty.write("\r").unwrap();
    let q2 = wait_for(&mut pty, "Which checks to enable?");
    assert!(
        q2.contains("✓ Auth") && q2.contains("select multiple"),
        "single-select auto-advances to Q2 and marks Q1 answered: {q2:?}"
    );

    pty.write("\r").unwrap();
    wait_for(&mut pty, "1 selected");
    pty.write("\x1b[B").unwrap();
    pty.write(" ").unwrap();
    wait_for(&mut pty, "2 selected");

    pty.write("\x1b[B").unwrap();
    wait_for(&mut pty, "▸ [ Next → ]");
    pty.write("\r").unwrap();

    let review = wait_for_screen(
        &mut pty,
        |text| text.contains("Review your answers") && !text.contains("review…"),
        "multi-question review screen visible",
    );
    assert!(
        review.contains("OAuth 2.0 (Recommended)")
            && review.contains("prefer PKCE")
            && review.contains("Submit answers"),
        "review summarizes both questions and notes: {review:?}"
    );

    pty.write("\r").unwrap();
    wait_for(&mut pty, "Batch configuration saved.");

    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 2);
    let tools = tool_messages(&requests[1]);
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].0, "ask_batch_1");
    assert!(
        tools[0]
            .1
            .contains("Q: Which auth method?\nA: OAuth 2.0 (Recommended)\nNote: prefer PKCE")
            && tools[0]
                .1
                .contains("Q: Which checks to enable?\nA:\n- Lint\n- Tests"),
        "batch ask delivers structured answers and notes for every question: {:?}",
        tools[0].1
    );
}
