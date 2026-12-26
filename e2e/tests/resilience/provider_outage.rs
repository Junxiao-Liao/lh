use std::{
    process::Output,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use lh_e2e::{
    fixtures::{MockWebBackendServer, TestFixture, WebReply},
    pty::{status_line, wait_for, wait_for_screen},
};
use serde_json::{Value, json};

fn answer(text: &str) -> WebReply {
    WebReply::json(
        200,
        &json!({ "choices": [{ "message": { "content": text }, "finish_reason": "stop" }] }),
    )
}

fn refusal(status: u16, message: &str) -> WebReply {
    WebReply::json(status, &json!({ "error": { "message": message } }))
}

fn server_that_refuses_once(refused: WebReply) -> MockWebBackendServer {
    let served = AtomicUsize::new(0);
    MockWebBackendServer::start(move |_| match served.fetch_add(1, Ordering::SeqCst) {
        0 => refused.clone(),
        _ => answer("BACK_AGAIN"),
    })
}

fn ask(fixture: &TestFixture, server: &MockWebBackendServer) -> Output {
    fixture.configured_mock_server(&server.base_url());
    fixture.run_exec_raw(&["--jsonl", "question"], None, &[])
}

fn events(output: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

#[test]
fn a_run_goes_on_after_an_outage_and_says_that_it_waited() {
    let fixture = TestFixture::new("outage-exec");
    let server = server_that_refuses_once(refusal(503, "overloaded"));
    let output = ask(&fixture, &server);
    assert!(output.status.success(), "{output:?}");
    let events = events(&output);
    let pause = events
        .iter()
        .find(|event| event["type"] == "request_paused")
        .expect("a pause in the output");
    assert!(
        pause["reason"].as_str().unwrap().contains("overloaded"),
        "{pause}"
    );
    let delay = pause["delay_ms"].as_u64().unwrap();
    assert!((375..=625).contains(&delay), "{pause}");
    assert_eq!(events.last().unwrap()["final_text"], "BACK_AGAIN");
}

#[test]
fn a_long_pause_is_shown_and_ends_with_esc() {
    let fixture = TestFixture::new("outage-pause");
    let server = server_that_refuses_once(
        refusal(429, "too many requests this minute").with_header("retry-after", "300"),
    );
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");
    pty.write("question\r").unwrap();
    let paused = wait_for(&mut pty, "next try in ");
    assert!(paused.contains("too many requests this minute"), "{paused}");
    assert!(status_line(&paused).contains("esc stop"), "{paused}");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "│ interrupted");
    pty.write("again\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("BACK_AGAIN") && !screen.contains("next try"),
        "the next answer",
    );
}

#[cfg(unix)]
#[test]
fn a_run_ends_with_ctrl_c_during_a_pause() {
    use std::time::Instant;

    use lh_e2e::process::ChildGuard;
    use nix::{
        sys::signal::{Signal, kill},
        unistd::Pid,
    };

    let fixture = TestFixture::new("outage-interrupt");
    let server =
        server_that_refuses_once(refusal(503, "overloaded").with_header("retry-after", "300"));
    fixture.configured_mock_server(&server.base_url());
    let mut run = ChildGuard::spawn(fixture.command(&["exec", "question"])).unwrap();
    let started = Instant::now();
    while server.requests().is_empty() {
        assert!(started.elapsed() < Duration::from_secs(20), "no request");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(300));
    let interrupted = Instant::now();
    kill(
        Pid::from_raw(i32::try_from(run.id()).unwrap()),
        Signal::SIGINT,
    )
    .unwrap();
    run.wait().unwrap();
    assert!(
        interrupted.elapsed() < Duration::from_secs(5),
        "{:?}",
        interrupted.elapsed()
    );
}

#[test]
fn a_run_that_would_wait_for_hours_ends_at_once_and_names_the_time() {
    let fixture = TestFixture::new("outage-hours");
    let server = server_that_refuses_once(
        refusal(429, "weekly limit reached").with_header("retry-after", "7500"),
    );
    let output = ask(&fixture, &server);
    assert!(!output.status.success(), "{output:?}");
    let events = events(&output);
    let message = events.last().unwrap()["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("weekly limit reached; try again in 2h 5m"),
        "{message}"
    );
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn used_up_credit_ends_the_run_at_once() {
    let fixture = TestFixture::new("outage-credit");
    let server = server_that_refuses_once(WebReply::json(
        429,
        &json!({ "error": { "message": "check your plan", "code": "insufficient_quota" } }),
    ));
    let output = ask(&fixture, &server);
    assert!(!output.status.success(), "{output:?}");
    let events = events(&output);
    let message = events.last().unwrap()["error"]["message"].as_str().unwrap();
    assert!(message.contains("check your plan"), "{message}");
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn a_time_that_no_clock_can_hold_ends_the_run_with_its_reason() {
    let fixture = TestFixture::new("outage-endless");
    let served = AtomicUsize::new(0);
    let server =
        MockWebBackendServer::start(move |_| match served.fetch_add(1, Ordering::SeqCst) {
            0 | 1 => refusal(503, "overloaded"),
            _ => refusal(429, "come back never").with_header("retry-after", &u64::MAX.to_string()),
        });
    let output = ask(&fixture, &server);
    assert!(!output.status.success(), "{output:?}");
    let events = events(&output);
    let message = events.last().unwrap()["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("come back never; try again in "),
        "{message}"
    );
}

fn server_that_refuses_the_subagent_once(refused: WebReply) -> MockWebBackendServer {
    let served = AtomicUsize::new(0);
    MockWebBackendServer::start(move |_| match served.fetch_add(1, Ordering::SeqCst) {
        0 => WebReply::json(
            200,
            &json!({ "choices": [{
                "message": { "tool_calls": [{
                    "id": "delegate",
                    "type": "function",
                    "function": {
                        "name": "subagent",
                        "arguments": json!({
                            "agent": "explore",
                            "task": "look around",
                            "description": "look around"
                        }).to_string()
                    }
                }] },
                "finish_reason": "tool_calls"
            }] }),
        ),
        1 => refused.clone(),
        _ => answer("BACK_AGAIN"),
    })
}

#[test]
fn a_run_says_that_its_subagent_waits() {
    let fixture = TestFixture::new("outage-subagent-exec");
    let server = server_that_refuses_the_subagent_once(refusal(503, "overloaded"));
    let output = ask(&fixture, &server);
    assert!(output.status.success(), "{output:?}");
    let events = events(&output);
    let pause = events
        .iter()
        .find(|event| event["type"] == "request_paused")
        .expect("a pause in the output");
    assert!(
        pause["reason"].as_str().unwrap().contains("overloaded"),
        "{pause}"
    );
}

#[test]
fn the_pause_of_a_subagent_is_shown_while_the_turn_waits_for_it() {
    let fixture = TestFixture::new("outage-subagent-pause");
    let server = server_that_refuses_the_subagent_once(
        refusal(429, "too many requests this minute").with_header("retry-after", "300"),
    );
    fixture.configured_mock_server(&server.base_url());
    fixture.configure_key("approval.mode", "yolo");
    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");
    pty.write("question\r").unwrap();
    let paused = wait_for(&mut pty, "next try in ");
    assert!(paused.contains("too many requests this minute"), "{paused}");
    pty.write("\x1b").unwrap();
    let ended = wait_for(&mut pty, "│ interrupted");
    assert!(!ended.contains("next try"), "{ended}");
}

#[test]
fn an_ended_pause_is_not_shown_for_the_work_after_it() {
    let served = AtomicUsize::new(0);
    let work_was_seen = Arc::new(AtomicBool::new(false));
    let may_answer = Arc::clone(&work_was_seen);
    let server =
        MockWebBackendServer::start(move |_| match served.fetch_add(1, Ordering::SeqCst) {
            0 => refusal(429, "too many requests this minute").with_header("retry-after", "300"),
            _ => {
                while !may_answer.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(20));
                }
                answer("BACK_AGAIN")
            }
        });
    let fixture = TestFixture::new("outage-ended-pause");
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");
    pty.write("question\r").unwrap();
    wait_for(&mut pty, "next try in ");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "│ interrupted");
    pty.write("/subtask explore look around\r").unwrap();
    let working = wait_for_screen(
        &mut pty,
        |screen| screen.contains("running · esc stop"),
        "the work of the subagent",
    );
    work_was_seen.store(true, Ordering::SeqCst);
    assert!(!working.contains("next try"), "{working}");
    wait_for(&mut pty, "BACK_AGAIN");
}
