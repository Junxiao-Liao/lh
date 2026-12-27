use std::sync::atomic::{AtomicUsize, Ordering};

use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::{MockWebBackendServer, TestFixture, WebReply};
use serde_json::{Value, json};

const FORMATS: [&str; 4] = ["chat-completions", "responses", "messages", "gemini"];

struct Run {
    events: Vec<Value>,
    requests: usize,
}

impl Run {
    fn failure(&self) -> &str {
        self.events.last().unwrap()["error"]["message"]
            .as_str()
            .unwrap_or_default()
    }

    fn answer(&self) -> Option<&str> {
        self.events.last().unwrap()["final_text"].as_str()
    }

    fn pauses(&self) -> Vec<&Value> {
        self.events
            .iter()
            .filter(|event| event["type"] == "request_paused")
            .collect()
    }

    fn first_delay_ms(&self) -> u64 {
        self.pauses()[0]["delay_ms"].as_u64().unwrap()
    }
}

fn ask(tag: &str, format: &str, refused: WebReply) -> Run {
    let fixture = TestFixture::new(tag);
    let served = AtomicUsize::new(0);
    let answered = streamed_answer(format);
    let server =
        MockWebBackendServer::start(move |_| match served.fetch_add(1, Ordering::SeqCst) {
            0 => refused.clone(),
            _ => answered.clone(),
        });
    fixture.configured_mock_server(&server.base_url());
    fixture.configure_scoped_value("protocol", format, WriteScope::Global);
    let output = fixture.run_exec_raw(&["--jsonl", "question"], None, &[]);
    Run {
        events: String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect(),
        requests: server.requests().len(),
    }
}

fn frames(frames: &[Value]) -> WebReply {
    let body = frames
        .iter()
        .map(|frame| match frame["type"].as_str() {
            Some(kind) => format!("event: {kind}\ndata: {frame}\n\n"),
            None => format!("data: {frame}\n\n"),
        })
        .collect::<String>();
    WebReply::raw_json(200, body).with_header("content-type", "text/event-stream")
}

fn streamed_answer(format: &str) -> WebReply {
    match format {
        "responses" => frames(&[
            json!({ "type": "response.output_text.delta", "delta": "BACK_AGAIN" }),
            json!({ "type": "response.completed", "response": { "status": "completed" } }),
        ]),
        "messages" => frames(&[
            json!({ "type": "message_start", "message": { "usage": { "input_tokens": 5 } } }),
            json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
            json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": "BACK_AGAIN" } }),
            json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn" }, "usage": { "output_tokens": 2 } }),
            json!({ "type": "message_stop" }),
        ]),
        "gemini" => frames(&[json!({ "candidates": [{
            "content": { "parts": [{ "text": "BACK_AGAIN" }] }, "finishReason": "STOP"
        }] })]),
        _ => frames(&[json!({ "choices": [{
            "delta": { "content": "BACK_AGAIN" }, "finish_reason": "stop"
        }] })]),
    }
}

fn streamed_error(format: &str, code: &str, message: &str) -> WebReply {
    frames(&[match format {
        "responses" => json!({ "type": "response.failed", "response": {
            "status": "failed", "error": { "code": code, "message": message }
        } }),
        "messages" => json!({ "type": "error", "error": { "type": code, "message": message } }),
        _ => json!({ "error": { "code": code, "message": message } }),
    }])
}

fn refusal(status: u16, message: &str) -> WebReply {
    WebReply::json(status, &json!({ "error": { "message": message } }))
}

#[test]
fn an_error_inside_an_answer_ends_the_run_when_trying_again_cannot_help() {
    for format in FORMATS {
        for (code, expected) in [
            ("billing_error", "no credit left"),
            ("authentication_error", "authentication failed"),
            ("permission_error", "access denied"),
            ("invalid_request_error", "invalid request"),
        ] {
            let run = ask(
                "kinds-stream-final",
                format,
                streamed_error(format, code, "REFUSED_HERE"),
            );
            assert!(
                run.failure().contains(expected),
                "{format} {code}: {:?}",
                run.events
            );
            assert!(
                run.failure().contains("REFUSED_HERE"),
                "{format} {code}: {:?}",
                run.events
            );
            assert_eq!(run.requests, 1, "{format} {code}");
        }
    }
}

#[test]
fn an_error_inside_an_answer_that_passes_is_waited_for() {
    for format in FORMATS {
        for code in ["rate_limit_error", "overloaded_error"] {
            let run = ask(
                "kinds-stream-passing",
                format,
                streamed_error(format, code, "REFUSED_HERE"),
            );
            assert_eq!(
                run.answer(),
                Some("BACK_AGAIN"),
                "{format} {code}: {:?}",
                run.events
            );
            assert_eq!(run.requests, 2, "{format} {code}");
        }
    }
}

#[test]
fn an_error_in_a_complete_answer_with_status_200_is_not_taken_for_an_answer() {
    for format in FORMATS {
        let refused = WebReply::json(
            200,
            &json!({ "error": { "code": 402, "message": "REFUSED_HERE" } }),
        );
        let run = ask("kinds-whole-answer", format, refused);
        assert!(
            run.failure().contains("no credit left"),
            "{format}: {:?}",
            run.events
        );
        assert_eq!(run.requests, 1, "{format}");
    }
}

#[test]
fn a_status_that_trying_again_cannot_change_ends_the_run_at_once() {
    for (status, expected) in [
        (402, "no credit left"),
        (403, "access denied"),
        (404, "model or address not found"),
        (422, "invalid request"),
        (501, "not supported by the server"),
        (505, "not supported by the server"),
    ] {
        let run = ask(
            "kinds-status-final",
            "chat-completions",
            refusal(status, "REFUSED_HERE").with_header("x-request-id", "req-77"),
        );
        assert!(
            run.failure().contains(expected),
            "{status}: {:?}",
            run.events
        );
        assert!(
            run.failure().contains("(request req-77)"),
            "{status}: {:?}",
            run.events
        );
        assert_eq!(run.requests, 1, "{status}");
    }
}

#[test]
fn a_status_that_passes_is_tried_again() {
    for status in [408, 409, 425, 499, 500, 502, 503, 504, 520, 524, 529] {
        let run = ask(
            "kinds-status-passing",
            "chat-completions",
            refusal(status, "REFUSED_HERE"),
        );
        assert_eq!(
            run.answer(),
            Some("BACK_AGAIN"),
            "{status}: {:?}",
            run.events
        );
        let delay = run.first_delay_ms();
        assert!((375..=625).contains(&delay), "{status}: {delay}");
    }
}

#[test]
fn a_daily_quota_without_a_time_ends_the_run_at_once() {
    let run = ask(
        "kinds-daily",
        "chat-completions",
        refusal(429, "Rate limit exceeded: free-models-per-day"),
    );
    assert!(run.failure().contains("quota used up"), "{:?}", run.events);
    assert_eq!(run.requests, 1);
}

#[test]
fn the_time_named_by_the_provider_is_waited_for() {
    let now_ms = lh_e2e::fixtures::hours_ago_ms(0);
    let limited = || refusal(429, "slow down");
    let in_ms = |delay: i64| (now_ms + delay).to_string();
    let cases = [
        (
            "reset-ms",
            limited().with_header("x-ratelimit-reset", &in_ms(8000)),
            2000,
            9_200,
        ),
        (
            "retry-after-ms",
            limited().with_header("retry-after-ms", "2500"),
            2500,
            2900,
        ),
        (
            "retry-after",
            limited().with_header("retry-after", "3"),
            3000,
            3450,
        ),
        (
            "used-up-limit",
            limited()
                .with_header("x-ratelimit-remaining-requests", "0")
                .with_header("x-ratelimit-reset-requests", "3s")
                .with_header("x-ratelimit-remaining-tokens", "900")
                .with_header("x-ratelimit-reset-tokens", "6m0s"),
            3000,
            3450,
        ),
        ("without-a-time", limited(), 2000, 2300),
        (
            "per-minute",
            refusal(429, "Rate limit exceeded: free-models-per-min"),
            10_000,
            11_500,
        ),
    ];
    std::thread::scope(|scope| {
        for (tag, refused, shortest, longest) in cases {
            scope.spawn(move || {
                let run = ask(&format!("kinds-{tag}"), "chat-completions", refused);
                assert_eq!(run.answer(), Some("BACK_AGAIN"), "{tag}: {:?}", run.events);
                let delay = run.first_delay_ms();
                assert!((shortest..=longest).contains(&delay), "{tag}: {delay}");
            });
        }
    });
}

#[test]
fn only_a_reached_limit_waits_for_the_reset_of_the_limits() {
    let run = ask(
        "kinds-outage-with-reset",
        "chat-completions",
        refusal(502, "REFUSED_HERE")
            .with_header("x-ratelimit-reset", "7200")
            .with_header("x-ratelimit-remaining-requests", "0")
            .with_header("x-ratelimit-reset-requests", "2h"),
    );
    assert_eq!(run.answer(), Some("BACK_AGAIN"), "{:?}", run.events);
    assert!((375..=625).contains(&run.first_delay_ms()));
}

#[test]
fn a_too_large_request_is_no_rate_limit_whatever_its_name_says() {
    let run = ask(
        "kinds-too-large",
        "chat-completions",
        WebReply::json(
            413,
            &json!({ "error": {
                "code": "rate_limit_exceeded",
                "message": "Request too large for the tokens per minute of this model"
            } }),
        ),
    );
    assert!(run.pauses().is_empty(), "{:?}", run.events);
}
