use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::{line_containing, status_line, wait_for, wait_for_screen};
use serde_json::json;

use super::{fixture_with, open, reopen, text, wait_for_end_of_turn};

fn answer_using(text: &str, prompt_tokens: u64) -> MockTurnReply {
    MockTurnReply::Raw {
        content_type: "text/event-stream",
        payload: format!(
            "data: {}\n\ndata: [DONE]\n\n",
            json!({
                "choices": [{ "delta": { "content": text }, "finish_reason": "stop" }],
                "usage": { "prompt_tokens": prompt_tokens, "completion_tokens": 100 }
            })
        ),
    }
}

fn shown_percent(screen: &str) -> Option<u64> {
    let (_, after) = status_line(screen).split_once("ctx ")?;
    after.split_once('%')?.0.parse().ok()
}

#[test]
fn the_filled_share_of_the_context_is_known_after_a_resume_and_a_compaction() {
    let words = "many words of an answer ".repeat(40);
    let server = MockLlmServer::start_texts(vec![
        answer_using(&format!("{words}FIRST_END"), 8_000),
        answer_using(&format!("{words}SECOND_END"), 16_284),
        text("SHORT_SUMMARY"),
    ]);
    let fixture = fixture_with("context-size", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("first question\r").unwrap();
    wait_for_end_of_turn(&mut pty, "FIRST_END");
    pty.write("second question\r").unwrap();
    let answered = wait_for_end_of_turn(&mut pty, "SECOND_END");
    assert!(answered.contains("ctx 50% 16k/33k"), "{answered}");

    drop(pty);
    let mut pty = reopen(&fixture, 100, 30);
    wait_for(&mut pty, "ctx 50% 16k/33k");
    pty.write("/context\r").unwrap();
    let context = wait_for(&mut pty, "in use");
    let in_use = line_containing(&context, "in use").unwrap();
    assert!(
        in_use.contains("16k of 33k") && in_use.contains("50%"),
        "{context}"
    );
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("in use"),
        "the conversation again",
    );

    pty.write("/compact\r\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("compacted") && shown_percent(screen).is_some_and(|it| it < 40),
        "a smaller share after the compaction",
    );
}

#[test]
fn the_size_of_the_context_follows_a_stopped_answer_and_a_step_back() {
    let server = MockLlmServer::start_texts(vec![
        answer_using("FIRST_ANSWER", 8_000),
        MockTurnReply::GatedPartialText {
            prefix: format!("{}LONG_PART", "many words of an answer ".repeat(1_400)),
        },
    ]);
    let fixture = fixture_with("context-stopped", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("first question\r").unwrap();
    wait_for_end_of_turn(&mut pty, "FIRST_ANSWER");
    wait_for(&mut pty, "ctx 25%");
    pty.write("second question\r").unwrap();
    wait_for(&mut pty, "LONG_PART");
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| shown_percent(screen).is_some_and(|it| it > 40),
        "the stopped answer is counted",
    );

    pty.write("/tree\r").unwrap();
    wait_for(&mut pty, "lh › tree");
    pty.write("\x1b[A\x1b[A\r").unwrap();
    wait_for(&mut pty, "conversation rewound");
    wait_for(&mut pty, "ctx 25%");
    server.release_holds();
}

#[test]
fn a_full_context_is_summarized_for_a_model_that_an_extension_declares() {
    let long_answer = "many words of an answer ".repeat(1_400);
    let server = MockLlmServer::start_texts(vec![
        answer_using(&long_answer, 12_000),
        answer_using("SECOND_ANSWER", 25_000),
        text("SHORT_SUMMARY"),
        text("AFTER_THE_SUMMARY"),
    ]);
    let fixture = fixture_with("context-full", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("first question\r").unwrap();
    let half_full = wait_for_end_of_turn(&mut pty, "ctx 37%");
    assert!(!half_full.contains("compact"), "{half_full}");
    pty.write("second question\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("compacted") && shown_percent(screen).is_some_and(|it| it < 40),
        "the summary of a full context",
    );
    pty.write("third question\r").unwrap();
    let continued = wait_for_end_of_turn(&mut pty, "AFTER_THE_SUMMARY");
    assert!(!continued.contains('✗'), "{continued}");
}

#[test]
fn the_window_of_a_model_from_another_provider_is_shown_at_once() {
    let server = MockLlmServer::start_texts(vec![answer_using("FIRST_ANSWER", 8_000)]);
    let fixture = fixture_with("context-other-model", &server);
    fixture.install_provider(
        "other",
        "other",
        &server.base_url(),
        "[[provider.models]]\nid = \"wide\"\ncontext_window = 65536\noutput_limit = 8192\ninput_image = false\n",
        None,
    );
    let mut pty = open(&fixture, 100, 30);
    pty.write("first question\r").unwrap();
    wait_for_end_of_turn(&mut pty, "FIRST_ANSWER");
    wait_for(&mut pty, "ctx 25% 8.1k/33k");
    pty.write("/model wide\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| {
            screen
                .lines()
                .any(|line| line.contains('▶') && line.contains("wide") && !line.contains("/model"))
        },
        "the model of the other provider is selected",
    );
    pty.write("\r").unwrap();
    wait_for(&mut pty, "ctx 12% 8.1k/66k");
}
