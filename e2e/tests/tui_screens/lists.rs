use crate::{END, ESC, HOME, RIGHT, SHIFT_TAB, configured, press, selected_row};
use lh_e2e::fixtures::{TestFixture, wait_for_project_config_value};
use lh_e2e::mock_llm::MockChatServer;
use lh_e2e::pty::{status_line, wait_for, wait_for_screen};

const PROVIDER_WITH_KEY: &str = r#"name = "keyed"
version = "0.1.0"
entry = "main.lua"
kinds = []

[provider]
id = "keyed"
base_url = "http://127.0.0.1:9"
format = "chat-completions"
[provider.auth]
kind = "api-key"
[[provider.models]]
id = "k1"
context_window = 32768
input_image = false
"#;

#[test]
fn logout_lists_only_what_is_saved_and_login_keeps_its_place() {
    let fixture = configured("screens-login");
    let source = fixture.write_extension("keyed-ext", PROVIDER_WITH_KEY, "return {}\n");
    fixture.install_extension(&source, None);
    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Quick Start");
    press(&mut pty, "/logout\r");
    wait_for(&mut pty, "No saved keys or sign-ins.");
    press(&mut pty, ESC);
    wait_for(&mut pty, "Quick Start");

    press(&mut pty, "/login\r");
    wait_for(&mut pty, "lh › login");
    press(&mut pty, "keyed");
    wait_for_screen(
        &mut pty,
        |s| selected_row(s).contains("keyed"),
        "the provider that was searched for",
    );
    press(&mut pty, "\r");
    wait_for(&mut pty, "lh › login › keyed");
    press(&mut pty, ESC);
    wait_for_screen(
        &mut pty,
        |s| s.contains("┃  keyed") && selected_row(s).contains("keyed"),
        "the same search and row as before",
    );
    press(&mut pty, "\r");
    wait_for(&mut pty, "lh › login › keyed");
    press(&mut pty, "made-up-key\r");
    wait_for(&mut pty, "saved API key for keyed");

    press(&mut pty, "/logout\r");
    let saved = wait_for_screen(
        &mut pty,
        |s| s.contains("lh › logout") && selected_row(s).contains("keyed"),
        "the saved key",
    );
    assert!(!saved.contains("mock "), "{saved}");
    assert!(saved.contains("enter remove"), "{saved}");
}

#[test]
fn a_named_subagent_opens_its_task_and_typing_searches_the_tree() {
    let fixture = TestFixture::new("screens-tree");
    let server = MockChatServer::start(vec!["ALPHA_REPLY", "BETA_REPLY"]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");
    press(&mut pty, "/subtask general\r");
    let task = wait_for(&mut pty, "lh › subtask › general");
    assert!(task.contains("enter launch"), "{task}");
    press(&mut pty, ESC);
    wait_for(&mut pty, "▶ general");
    press(&mut pty, ESC);
    wait_for(&mut pty, "Quick Start");

    for (prompt, reply) in [
        ("FIRST_PROMPT", "ALPHA_REPLY"),
        ("NEXT_PROMPT", "BETA_REPLY"),
    ] {
        press(&mut pty, &format!("{prompt}\r"));
        wait_for_screen(
            &mut pty,
            |s| s.contains(reply) && !status_line(s).contains("running"),
            "a reply",
        );
    }
    press(&mut pty, "/tree\r");
    wait_for(&mut pty, "lh › tree");
    press(&mut pty, "alpha");
    let found = wait_for_screen(
        &mut pty,
        |s| s.contains("ALPHA_REPLY") && !s.contains("BETA_REPLY"),
        "only what matches the search",
    );
    assert!(found.contains("lh › tree"), "{found}");
    press(&mut pty, ESC);
    wait_for(&mut pty, "BETA_REPLY");
    assert!(pty.screen_text().contains("lh › tree"));
}

#[test]
fn choosing_a_reviewer_model_turns_the_auto_mode_on() {
    let fixture = TestFixture::new("screens-reviewer");
    fixture.suppress_official_extensions();
    fixture.install_mock_provider("http://127.0.0.1:9");
    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "lh › setup");
    press(&mut pty, ESC);
    wait_for(&mut pty, "Quit setup?");
    press(&mut pty, &format!("{RIGHT}\r"));
    wait_for(&mut pty, "/model");
    press(&mut pty, SHIFT_TAB);
    wait_for_screen(
        &mut pty,
        |s| status_line(s).contains("allow_edits"),
        "the next mode",
    );
    press(&mut pty, SHIFT_TAB);
    wait_for_screen(
        &mut pty,
        |s| s.contains("model · Reviewer") && s.contains("m2  "),
        "the models for the reviewer",
    );
    press(&mut pty, "m2");
    wait_for_screen(&mut pty, |s| selected_row(s).contains("m2"), "m2");
    press(&mut pty, "\r");
    wait_for_project_config_value(&fixture, "approval.reviewer.model", Some("mock/m2"));
    wait_for_project_config_value(&fixture, "approval.mode", Some("auto"));
    wait_for_screen(
        &mut pty,
        |s| status_line(s).contains("auto"),
        "the auto mode",
    );
}

#[test]
fn the_plan_shows_its_main_keys_in_a_narrow_window_and_jumps_to_its_ends() {
    let fixture = TestFixture::new("screens-plan");
    let server = MockChatServer::start(vec!["ALPHA_REPLY"]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(60, 20);
    wait_for(&mut pty, "Quick Start");
    press(&mut pty, "hello\r");
    wait_for_screen(
        &mut pty,
        |s| s.contains("ALPHA_REPLY") && !status_line(s).contains("running"),
        "a reply",
    );
    press(&mut pty, "/plan\r");
    wait_for(&mut pty, "No steps yet.");
    for (number, step) in ["STEP_ONE", "STEP_TWO", "STEP_THREE"]
        .into_iter()
        .enumerate()
    {
        press(&mut pty, &format!("a{step}\r"));
        wait_for(&mut pty, &format!("0/{} done", number + 1));
    }
    let plan = wait_for_screen(
        &mut pty,
        |s| selected_row(s).contains("STEP_THREE"),
        "the last step",
    );
    assert!(plan.contains("a add · d delete"), "{plan}");
    assert!(plan.contains("esc close"), "{plan}");
    press(&mut pty, HOME);
    wait_for_screen(
        &mut pty,
        |s| selected_row(s).contains("STEP_ONE"),
        "the first step",
    );
    press(&mut pty, END);
    wait_for_screen(
        &mut pty,
        |s| selected_row(s).contains("STEP_THREE"),
        "the last step again",
    );
    let wrapped = "a step with so many words that it does not fit into one row END_OF_STEP";
    press(&mut pty, &format!("a{wrapped}\r"));
    let plan = wait_for(&mut pty, "END_OF_STEP");
    assert!(!plan.contains(wrapped), "{plan}");
    assert_eq!(plan.matches('▶').count(), 1, "{plan}");
}

#[test]
fn login_starts_with_the_text_after_the_command() {
    let fixture = configured("screens-login-text");
    for name in ["first", "second"] {
        let manifest = PROVIDER_WITH_KEY.replace("\"keyed\"", &format!("\"{name}\""));
        let source = fixture.write_extension(name, &manifest, "return {}\n");
        fixture.install_extension(&source, None);
    }
    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Quick Start");
    press(&mut pty, "/login second\r");
    let found = wait_for_screen(
        &mut pty,
        |s| s.contains("lh › login") && selected_row(s).contains("second"),
        "the provider that was named",
    );
    assert!(!found.contains("first"), "{found}");
}

#[test]
fn escape_closes_the_choice_of_an_effort_that_was_opened_directly() {
    let fixture = configured("screens-effort");
    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Quick Start");
    press(&mut pty, "/effort\r");
    wait_for(&mut pty, "enter select · esc cancel");
    press(&mut pty, ESC);
    wait_for_screen(
        &mut pty,
        |s| !s.contains("model · Primary") && s.contains("ask anything"),
        "the conversation",
    );
}
