use std::{fs, time::Duration};

use lh_core::api::project_state::resolve_workspace_root;
use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, tool_output};
use lh_e2e::pty::{compact_screen, line_containing, visible, wait_for, wait_for_screen};
use serde_json::json;

use super::{final_text, spawn_asking, tool_call};

const NEEDS_DECISION: &str = "REVIEW\nneeds your decision";

fn shows_wrapped(screen: &str, text: &str) -> bool {
    visible(screen).contains(&visible(text))
}

#[test]
fn an_approval_shows_the_whole_command_and_its_end() {
    let fixture = TestFixture::new("approval-command");
    let long_line = format!("echo {}; echo end-of-line", "word ".repeat(40));
    let script = (1..=20)
        .map(|step| format!("echo step {step}"))
        .collect::<Vec<_>>()
        .join("\n");
    let server = MockLlmServer::start(
        vec![
            tool_call("wide", "bash", json!({ "command": long_line })),
            tool_call(
                "long",
                "bash",
                json!({ "command": format!("{script}\necho very-last-step") }),
            ),
            final_text("Understood."),
        ],
        NEEDS_DECISION,
    );
    let mut pty = spawn_asking(&fixture, &server, "manual", (60, 20));
    wait_for(&mut pty, "/model");
    pty.write("run it\r").unwrap();
    let wide = wait_for(&mut pty, "enter confirm");
    assert!(!wide.contains("needs your decision"), "{wide}");
    assert_eq!(server.reviewer_request_count(), 0);
    assert!(wide.contains("end-of-line"), "{wide}");
    pty.write("\x1b").unwrap();

    let long = wait_for_screen(
        &mut pty,
        |text| text.contains("echo step 1") && text.contains("enter confirm"),
        "the second approval opens",
    );
    assert!(long.contains("more lines"), "{long}");
    assert!(!long.contains("very-last-step"), "{long}");
    pty.write("\x1b[F").unwrap();
    let end = wait_for(&mut pty, "echo very-last-step");
    assert!(end.contains("lines above"), "{end}");
    assert!(
        end.contains("1 allow once") && end.contains("esc deny"),
        "{end}"
    );
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Understood.");
}

#[test]
fn an_edit_is_shown_as_a_diff_and_asked_only_when_it_can_succeed() {
    let fixture = TestFixture::new("approval-edit");
    let before = "select 1;\n-- old remark\nselect 2;\n";
    fs::write(fixture.root.join("query.sql"), before).unwrap();
    let server = MockLlmServer::start(
        vec![
            tool_call(
                "missing",
                "edit",
                json!({ "files": [{ "path": "query.sql", "edits": [
                    { "old_text": "not in the file", "new_text": "x" }
                ] }] }),
            ),
            tool_call(
                "change",
                "edit",
                json!({ "files": [{ "path": "query.sql", "edits": [
                    { "old_text": "-- old remark\n", "new_text": "-- new remark\n" }
                ] }] }),
            ),
            tool_call(
                "create",
                "write",
                json!({ "path": "notes.txt", "content": "first line\nsecond line\n" }),
            ),
            final_text("All changed."),
        ],
        NEEDS_DECISION,
    );
    let mut pty = spawn_asking(&fixture, &server, "manual", (100, 36));
    wait_for(&mut pty, "/model");
    pty.write("change the remark\r").unwrap();

    let change = wait_for(&mut pty, "enter confirm");
    assert!(change.contains("Change query.sql?"), "{change}");
    assert!(change.contains("- -- old remark"), "{change}");
    assert!(change.contains("+ -- new remark"), "{change}");
    assert!(tool_output(&server, "missing").contains("not found"));
    assert_eq!(
        fs::read_to_string(fixture.root.join("query.sql")).unwrap(),
        before
    );
    pty.write("\r").unwrap();

    let create = wait_for_screen(
        &mut pty,
        |text| text.contains("Create notes.txt?") && text.contains("enter confirm"),
        "the new file is asked for",
    );
    assert!(create.contains("+ first line"), "{create}");
    assert!(create.contains("+ second line"), "{create}");
    assert!(!fixture.root.join("notes.txt").exists());
    pty.write("\r").unwrap();

    let done = wait_for(&mut pty, "All changed.");
    assert!(done.contains("edit query.sql"), "{done}");
    assert_eq!(
        fs::read_to_string(fixture.root.join("query.sql")).unwrap(),
        "select 1;\n-- new remark\nselect 2;\n"
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("notes.txt")).unwrap(),
        "first line\nsecond line\n"
    );
}

#[test]
fn an_edit_of_a_file_that_changed_while_asking_is_not_written() {
    let fixture = TestFixture::new("approval-stale");
    fs::write(fixture.root.join("plan.txt"), "one\ntwo\nthree\n").unwrap();
    let server = MockLlmServer::start(
        vec![
            tool_call(
                "change",
                "edit",
                json!({ "files": [{ "path": "plan.txt", "edits": [
                    { "old_text": "two\n", "new_text": "2\n" }
                ] }] }),
            ),
            final_text("Understood."),
        ],
        NEEDS_DECISION,
    );
    let mut pty = spawn_asking(&fixture, &server, "manual", (100, 30));
    wait_for(&mut pty, "/model");
    pty.write("change it\r").unwrap();
    wait_for(&mut pty, "enter confirm");
    fs::write(
        fixture.root.join("plan.txt"),
        "one\ntwo\nadded by the user\n",
    )
    .unwrap();
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Understood.");
    assert_eq!(
        fs::read_to_string(fixture.root.join("plan.txt")).unwrap(),
        "one\ntwo\nadded by the user\n"
    );
}

#[test]
fn approvals_of_subagents_and_tool_servers_show_everything_passed_on() {
    let fixture = TestFixture::new("approval-passed-on");
    let server = MockLlmServer::start(
        vec![
            tool_call(
                "helper",
                "subagent",
                json!({
                    "action": "spawn",
                    "agent": "general",
                    "description": "Short title",
                    "task": "Rename the parser.\n\nThen delete the old module.",
                }),
            ),
            tool_call(
                "remote",
                "mcp_call",
                json!({
                    "server": "notes",
                    "tool": "stdio_echo",
                    "arguments": { "text": "first line\nthen the last line" },
                }),
            ),
            final_text("Understood."),
        ],
        NEEDS_DECISION,
    );
    fixture.configured_mcp(&server);
    fixture.add_mock_stdio_mcp_server("notes", &[]);
    fixture.configure_key("approval.mode", "manual");
    let mut pty = fixture.spawn_tui_with_args(&["delegate it"], &[], 100, 36);
    let helper = wait_for(&mut pty, "enter confirm");
    assert!(helper.contains("Start general"), "{helper}");
    assert!(helper.contains("Rename the parser."), "{helper}");
    assert!(helper.contains("Then delete the old module."), "{helper}");
    pty.write("\x1b").unwrap();

    let remote = wait_for_screen(
        &mut pty,
        |text| text.contains("stdio_echo on notes") && text.contains("enter confirm"),
        "the tool call of the server is asked for",
    );
    assert!(remote.contains("then the last line"), "{remote}");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Understood.");
}

#[test]
fn always_says_what_it_remembers_and_remembers_only_that() {
    let fixture = TestFixture::new("approval-always");
    let project = resolve_workspace_root(&fixture.root).unwrap();
    let base = project.parent().unwrap();
    let outside = |name: &str| {
        let path = base.join(name);
        fs::write(&path, format!("content of {name}\n")).unwrap();
        path
    };
    let (first, second) = (outside("first.txt"), outside("second.txt"));
    let folder = base.join("folder");
    fs::create_dir(&folder).unwrap();
    let read =
        |call_id: &str, path: &std::path::Path| tool_call(call_id, "read", json!({ "path": path }));
    let server = MockLlmServer::start(
        vec![
            read("r1", &first),
            read("r2", &first),
            read("r3", &second),
            read("r4", &folder),
            tool_call(
                "add",
                "bash",
                json!({ "command": "git add \"two words.txt\" 'a  b'" }),
            ),
            final_text("Understood."),
        ],
        NEEDS_DECISION,
    );
    let mut pty = spawn_asking(&fixture, &server, "allow_edits", (160, 36));
    wait_for(&mut pty, "/model");
    pty.write("read them\r").unwrap();
    let asked = wait_for(&mut pty, "enter confirm");
    assert!(
        shows_wrapped(&asked, &format!("always: reading {}", first.display())),
        "{asked}"
    );
    assert!(asked.contains("2 always, this session"), "{asked}");
    assert!(asked.contains("3 always, this project"), "{asked}");
    pty.write("\x1b[C\r").unwrap();

    let other = wait_for_screen(
        &mut pty,
        |text| {
            shows_wrapped(text, &format!("Read {}?", second.display()))
                && text.contains("enter confirm")
        },
        "another file is asked for again",
    );
    assert!(!shows_wrapped(
        &other,
        &format!("always: reading {}", first.display())
    ));
    pty.write("\x1b").unwrap();
    let directory = wait_for_screen(
        &mut pty,
        |text| text.contains("reading everything in") && text.contains("enter confirm"),
        "a directory is granted with all it contains",
    );
    assert!(
        shows_wrapped(&directory, &format!("in {}", folder.display())),
        "{directory}"
    );
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |text| {
            text.contains("start with `git add 'two words.txt' 'a  b'`, in this project")
                && text.contains("enter confirm")
        },
        "the arguments of a command keep their quotes",
    );
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Understood.");
    assert!(tool_output(&server, "r1").contains("content of first.txt"));
    assert!(tool_output(&server, "r2").contains("content of first.txt"));
    assert!(tool_output(&server, "r3").contains("the user rejected the action"));

    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "Approvals");
    pty.write("\x1b[B").unwrap();
    let saved = wait_for(&mut pty, "Saved permissions");
    let row = line_containing(&saved, "reading ").unwrap();
    assert!(row.contains("session"), "{row}");
    pty.write("\x1b[C").unwrap();
    wait_for(&mut pty, "enter change");
    pty.write("\x1b[B").unwrap();
    let whole = compact_screen(&format!("reading {}", first.display()));
    wait_for_screen(
        &mut pty,
        |text| text.contains("▶ reading ") && compact_screen(text).contains(&whole),
        "the selected permission is shown in full",
    );
}

#[test]
fn trusting_a_server_of_the_project_shows_its_whole_command() {
    let fixture = TestFixture::new("approval-trust");
    let server = MockLlmServer::start(
        vec![
            tool_call(
                "remote",
                "mcp_call",
                json!({ "server": "notes", "tool": "stdio_echo", "arguments": { "text": "hello" } }),
            ),
            final_text("Understood."),
        ],
        "ALLOW",
    );
    fixture.configured_mcp(&server);
    fixture.add_mcp_server(
        "notes",
        &[
            "--project",
            "--env",
            "NOTES_TOKEN=do-not-show",
            "--",
            "sh",
            "-c",
            "echo started > started.txt",
        ],
    );
    let mut pty = fixture.spawn_tui_with_args(&["use the notes"], &[], 100, 30);
    let trust = wait_for(&mut pty, "enter confirm");
    assert!(trust.contains("Trust notes?"), "{trust}");
    assert!(
        trust.contains("sh -c 'echo started > started.txt'"),
        "{trust}"
    );
    assert!(trust.contains("NOTES_TOKEN"), "{trust}");
    assert!(!trust.contains("do-not-show"), "{trust}");
    assert!(trust.contains("1 trust until it changes"), "{trust}");
    std::thread::sleep(Duration::from_millis(1_500));
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Understood.");
    pty.write("\x0f").unwrap();
    let denied = wait_for_screen(
        &mut pty,
        |screen| !screen.contains("brief ctrl+o"),
        "full output",
    );
    let call = line_containing(&denied, "mcp_call").unwrap();
    assert!(call.contains("ms"), "the wait counts as tool time: {call}");
    assert!(!fixture.root.join("started.txt").exists());
}

#[test]
fn an_approval_spells_out_characters_that_cannot_be_seen() {
    let fixture = TestFixture::new("approval-hidden-characters");
    let server = MockLlmServer::start(
        vec![
            tool_call(
                "hidden",
                "bash",
                json!({ "command": "echo a\u{202e}b\u{200b}c\u{3164}d\u{a0}e\u{e0041}f 日\u{3000}本\r\necho end" }),
            ),
            final_text("Understood."),
        ],
        NEEDS_DECISION,
    );
    let mut pty = spawn_asking(&fixture, &server, "manual", (100, 30));
    wait_for(&mut pty, "/model");
    pty.write("run it\r").unwrap();
    let asked = wait_for(&mut pty, "enter confirm");
    assert!(
        asked.contains(r"a\u{202e}b\u{200b}c\u{3164}d\u{a0}e\u{e0041}f"),
        "{asked}"
    );
    assert!(asked.contains("日\u{3000}本\\r"), "{asked}");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Understood.");
}

#[test]
fn the_count_of_hidden_lines_is_the_whole_rest() {
    let fixture = TestFixture::new("approval-huge");
    let server = MockLlmServer::start(
        vec![
            tool_call(
                "huge",
                "write",
                json!({ "path": "huge.txt", "content": "line\n".repeat(7000) }),
            ),
            final_text("Understood."),
        ],
        NEEDS_DECISION,
    );
    let mut pty = spawn_asking(&fixture, &server, "manual", (100, 30));
    wait_for(&mut pty, "/model");
    pty.write("write it\r").unwrap();
    let asked = wait_for(&mut pty, "enter confirm");
    let hidden = line_containing(&asked, "more lines").unwrap();
    let count: usize = hidden
        .chars()
        .filter(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap();
    assert!((6900..7000).contains(&count), "{hidden}");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Understood.");
}

#[test]
fn a_write_without_changed_words_still_says_what_it_does() {
    let fixture = TestFixture::new("approval-quiet-writes");
    fs::write(fixture.root.join("windows.txt"), "one\r\ntwo\r\n").unwrap();
    let write = |call_id: &str, path: &str, content: &str| {
        tool_call(
            call_id,
            "write",
            json!({ "path": path, "content": content }),
        )
    };
    let server = MockLlmServer::start(
        vec![
            tool_call("look", "read", json!({ "path": "windows.txt" })),
            write("same", "windows.txt", "one\r\ntwo\r\n"),
            write("endings", "windows.txt", "one\ntwo\n"),
            write("empty", "empty.txt", ""),
            final_text("Understood."),
        ],
        NEEDS_DECISION,
    );
    let mut pty = spawn_asking(&fixture, &server, "manual", (100, 30));
    wait_for(&mut pty, "/model");
    pty.write("write them\r").unwrap();
    let mut asked = |shown: &str| {
        wait_for_screen(
            &mut pty,
            |text| text.contains(shown) && text.contains("enter confirm"),
            shown,
        );
        pty.write("\x1b").unwrap();
    };
    asked("The content stays the same.");
    asked(r"- one\r");
    asked("an empty file");
    wait_for(&mut pty, "Understood.");
}

#[test]
fn trusting_an_extension_of_the_project_shows_where_it_is_and_what_it_can_use() {
    let fixture = TestFixture::new("approval-extension-trust");
    let server = MockLlmServer::start(vec![final_text("Understood.")], "ALLOW");
    fixture.configured_mock_server(&server.base_url());
    let source = fixture.write_extension(
        "helper-ext",
        "name = \"helper\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nprimitives = [\"exec\"]\nkinds = [\"tool\"]\n",
        "return {}\n",
    );
    let install = fixture.run_lh(&["install", source.to_str().unwrap(), "-l"]);
    assert!(install.status.success(), "{install:?}");
    let installed = fixture
        .project_paths()
        .extensions_directory()
        .join("helper");
    fs::write(
        installed.join("main.lua"),
        "local changed = true\nreturn {}\n",
    )
    .unwrap();

    let mut pty = fixture.spawn_tui_with_args(&["hello"], &[], 200, 30);
    let trust = wait_for(&mut pty, "enter confirm");
    assert!(trust.contains("Trust helper?"), "{trust}");
    assert!(
        shows_wrapped(&trust, installed.to_str().unwrap()),
        "{trust}"
    );
    assert!(trust.contains("adds: tool"), "{trust}");
    assert!(trust.contains("can use: exec"), "{trust}");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "project extension helper is not trusted");
    wait_for(&mut pty, "Understood.");
}
