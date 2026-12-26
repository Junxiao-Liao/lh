use crate::{ESC, configured, press, selected_row};
use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::{status_line, system_path, wait_for, wait_for_screen};

const LONG_FOLDER: &str = "src/deeply/nested/folders/with/long/names/inside/of/each/other";

fn write_skill(fixture: &TestFixture, folder: &str, front_matter: &str) {
    let folder = fixture.root.join(".agents/skills").join(folder);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("SKILL.md"),
        format!("---\n{front_matter}\n---\nInstructions.\n"),
    )
    .unwrap();
}

#[test]
fn the_command_list_says_whether_enter_runs_a_command_or_waits_for_text() {
    let fixture = configured("screens-commands");
    let mut pty = fixture.spawn_tui(60, 20);
    wait_for(&mut pty, "Quick Start");
    press(&mut pty, "/btw");
    let needs_text = wait_for_screen(
        &mut pty,
        |s| selected_row(s).contains("/btw"),
        "the side question",
    );
    assert!(needs_text.contains("enter add text"), "{needs_text}");
    assert!(!needs_text.contains("enter run"), "{needs_text}");
    press(&mut pty, "\r");
    let completed = wait_for_screen(&mut pty, |s| !s.contains("Commands"), "the word alone");
    assert!(completed.contains("▶ /btw"), "{completed}");
    press(&mut pty, &"\x7f".repeat(5));

    press(&mut pty, "/compact");
    let runs = wait_for_screen(
        &mut pty,
        |s| selected_row(s).contains("/compact"),
        "the compaction",
    );
    assert!(runs.contains("enter run · tab add text"), "{runs}");
    press(&mut pty, "\r");
    wait_for(&mut pty, "send a message first");
}

#[test]
fn long_names_leave_room_for_what_tells_the_rows_apart() {
    let fixture = configured("screens-long-names");
    write_skill(
        &fixture,
        "long",
        "name: check-a-very-long-skill-name-that-goes-on-and-on\ndescription: SHORT_DESCRIPTION",
    );
    let folder = fixture.root.join(LONG_FOLDER);
    std::fs::create_dir_all(&folder).unwrap();
    for number in 1..=12 {
        std::fs::write(folder.join(format!("generated_{number}.rs")), "x").unwrap();
    }
    let mut pty = fixture.spawn_tui(60, 20);
    wait_for(&mut pty, "Quick Start");
    press(&mut pty, "/check-a-very");
    let skill = wait_for_screen(
        &mut pty,
        |s| selected_row(s).contains("/check-a-very"),
        "the skill",
    );
    assert!(
        selected_row(&skill).contains("SHORT_DESCRIPTION"),
        "{skill}"
    );
    assert!(skill.contains("that-goes-on-and-on"), "{skill}");
    press(&mut pty, ESC);
    press(&mut pty, &"\x7f".repeat(13));

    press(&mut pty, "@generated_1");
    let files = wait_for_screen(
        &mut pty,
        |s| s.contains("Files") && selected_row(s).contains("generated_1"),
        "the files",
    );
    assert!(
        files.contains("/other/generated_10.rs") && files.contains("/other/generated_1.rs"),
        "{files}"
    );
    assert!(files.contains("src/deeply/nested"), "{files}");
}

#[test]
fn skills_can_be_searched_and_say_why_one_cannot_be_used() {
    let fixture = configured("screens-skills");
    write_skill(
        &fixture,
        "notes",
        "allowed-tools:\n- read\n- write\nname: release-notes\ndescription: Write the notes of a release",
    );
    write_skill(
        &fixture,
        "taken",
        "name: model\ndescription: Something about models",
    );
    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Quick Start");
    press(&mut pty, "/skills\r");
    wait_for(&mut pty, "lh › skills");
    press(&mut pty, "something about");
    let taken = wait_for_screen(
        &mut pty,
        |s| selected_row(s).contains("/model"),
        "the skill with the name of a command",
    );
    assert!(
        selected_row(&taken).contains("a command already has this name"),
        "{taken}"
    );
    let skill_file = system_path(".agents/skills/taken/SKILL.md");
    assert!(taken.contains(&skill_file), "{taken}");
    assert!(!taken.contains("enter use"), "{taken}");
    press(&mut pty, &format!("{}notes", "\x7f".repeat(15)));
    wait_for_screen(
        &mut pty,
        |s| selected_row(s).contains("/release-notes") && s.contains("enter use"),
        "the skill that can be used",
    );
    press(&mut pty, "\r");
    wait_for(&mut pty, "▶ /release-notes");
}

#[test]
fn a_model_can_be_searched_for_with_the_command_and_a_long_name_keeps_the_way_to_stop() {
    let fixture = TestFixture::new("screens-long-model");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start_texts(vec![MockTurnReply::Hold]);
    let long_name = "a-model-with-a-very-long-name-for-testing-2026-12-preview";
    fixture.install_provider(
        "mockprov",
        "mock",
        &server.base_url(),
        &format!(
            "[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\n[[provider.models]]\nid = \"{long_name}\"\ncontext_window = 32768\ninput_image = false\n"
        ),
        None,
    );
    fixture.configure_model_blocking("mock/m1");
    let mut pty = fixture.spawn_tui(60, 20);
    wait_for(&mut pty, "Quick Start");
    press(&mut pty, "/model a-model\r");
    wait_for_screen(
        &mut pty,
        |s| selected_row(s).contains("a-model-with"),
        "the model that was searched for",
    );
    press(&mut pty, "\r");
    wait_for_screen(
        &mut pty,
        |s| status_line(s).contains("a-model-with-a-very-long-name"),
        "the chosen model",
    );
    press(&mut pty, "hello\r");
    let running = wait_for_screen(
        &mut pty,
        |s| status_line(s).contains("running"),
        "a running turn",
    );
    let bar = status_line(&running);
    assert!(bar.contains("a-model-with"), "{bar}");
    assert!(bar.trim_end().ends_with("esc stop"), "{bar}");
    server.release_holds();
}

#[test]
fn commands_that_need_a_conversation_say_so_before_the_first_message() {
    let fixture = configured("screens-before-first");
    let mut pty = fixture.spawn_tui(80, 24);
    for command in ["/plan", "/export"] {
        wait_for(&mut pty, "Quick Start");
        press(&mut pty, &format!("{command}\r"));
        let refused = wait_for(&mut pty, "send a message first");
        assert!(refused.contains("Quick Start"), "{command}: {refused}");
        press(&mut pty, "/help\r");
        wait_for(&mut pty, "lh › help");
        press(&mut pty, ESC);
        wait_for_screen(&mut pty, |s| !s.contains("lh › help"), "the help is closed");
    }
    assert!(fixture.session_ids().is_empty());
}

#[test]
fn an_empty_list_of_workflows_names_directories_that_can_be_used() {
    let fixture = configured("screens-no-workflows");
    let mut pty = fixture.spawn_tui(160, 30);
    wait_for(&mut pty, "Quick Start");
    press(&mut pty, "/dynamic-workflow\r");
    let empty = wait_for(&mut pty, "No workflows yet.");
    assert!(empty.contains(".agents/dynamic_workflows of"), "{empty}");
    let shared = system_path("global/dynamic_workflows for");
    assert!(empty.contains(&shared), "{empty}");
    assert!(!empty.contains("LH_DATA_DIR"), "{empty}");
}
