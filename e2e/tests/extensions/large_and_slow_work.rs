use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use lh_e2e::fixtures::{MockOutputCommand, MockWebBackendServer, TestFixture, WebReply};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use serde_json::{Value, json};

use super::backend_support::{call_tools, enable_backend, parse_output};

fn install_tool(fixture: &TestFixture, primitives: &str, body: &str) {
    fixture.suppress_official_extensions();
    let source = fixture.write_extension(
        "worker-ext",
        &format!(
            "name = \"worker\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nprimitives = [{primitives}]\nkinds = [\"tool\"]\n"
        ),
        &format!("register_tool(\"work\", \"Work\", {{ type = \"object\" }}, function(args)\n{body}\nend)\n"),
    );
    fixture.install_extension(&source, None);
}

fn work(fixture: &TestFixture, arguments: &[Value]) -> Vec<String> {
    let calls: Vec<(&str, Value)> = arguments
        .iter()
        .map(|arguments| ("work", arguments.clone()))
        .collect();
    call_tools(fixture, &calls)
}

fn numbered_lines(count: usize) -> String {
    (1..=count)
        .map(|line| format!("line {line} — paragraph of a long article\n"))
        .collect()
}

#[test]
fn an_extension_changes_a_long_file_without_losing_its_end() {
    let fixture = TestFixture::new("extension-long-file");
    install_tool(
        &fixture,
        "\"read-file\", \"write-file\"",
        "write_file(args.path, (read_file(args.path):gsub(\"line 1 \", \"LINE 1 \", 1)))\nreturn \"changed\"",
    );
    let text = numbered_lines(5_000);
    fs::write(fixture.root.join("long.txt"), &text).unwrap();
    fs::File::create(fixture.root.join("huge.bin"))
        .unwrap()
        .set_len(300 * 1024 * 1024)
        .unwrap();

    let outputs = work(
        &fixture,
        &[json!({ "path": "long.txt" }), json!({ "path": "huge.bin" })],
    );

    assert!(outputs[0].contains("changed"), "{outputs:?}");
    assert_eq!(
        fs::read_to_string(fixture.root.join("long.txt")).unwrap(),
        text.replacen("line 1 ", "LINE 1 ", 1)
    );
    assert!(outputs[1].contains("314572800 bytes"), "{outputs:?}");
}

#[test]
fn a_long_article_is_shown_from_its_beginning_and_can_be_read_on() {
    let fixture = TestFixture::new("trafilatura-long");
    let article = numbered_lines(3_000);
    let mock = MockOutputCommand::write(&fixture.root.join("trafilatura"), &article, None);
    enable_backend(
        &fixture,
        "fetch_trafilatura",
        &[&format!("command={}", mock.command)],
    );

    let outputs = call_tools(
        &fixture,
        &[(
            "trafilatura_fetch",
            json!({ "url": "https://example.invalid/article" }),
        )],
    );

    let shown = &outputs[0];
    assert!(shown.contains("\"complete\":true"), "{shown}");
    assert!(shown.contains("\n\nline 1 — paragraph"), "{shown}");
    assert!(shown.contains("bytes omitted"), "{shown}");
    let saved = shown
        .split_whitespace()
        .map(|word| word.trim_matches(|end: char| !end.is_alphanumeric() && end != '/'))
        .find(|word| word.ends_with(".out"))
        .expect("the whole article is saved");
    let saved = fs::read_to_string(fixture.root.join(saved)).unwrap();
    assert!(saved.trim_end().ends_with(article.trim_end()), "{saved}");
}

#[test]
fn a_text_that_is_one_long_line_is_shown_up_to_the_limit() {
    let fixture = TestFixture::new("extension-long-line");
    install_tool(
        &fixture,
        "",
        "return { title = \"One line\", text = string.rep(\"word \", 20000) }",
    );

    let shown = work(&fixture, &[json!({})]).remove(0);

    assert!(
        shown.contains("{\"title\":\"One line\"}\n\nword word "),
        "{shown}"
    );
    assert!(shown.matches("word ").count() > 10_000, "{shown}");
    assert!(shown.contains("bytes omitted"), "{shown}");
}

#[cfg(unix)]
#[test]
fn a_program_that_is_stopped_keeps_what_it_printed() {
    let fixture = TestFixture::new("extension-program-time");
    install_tool(
        &fixture,
        "\"exec\"",
        "local run = exec({ program = \"sh\", args = { \"-c\", args.command }, timeout_secs = 1 })\nreturn { timed_out = run.timed_out, output = run.output, truncated = run.truncated, bytes = run.total_bytes }",
    );

    let outputs = work(
        &fixture,
        &[
            json!({ "command": "echo begun; sleep 30" }),
            json!({ "command": "echo done" }),
        ],
    );

    assert_eq!(
        outputs
            .iter()
            .map(|output| parse_output(output))
            .collect::<Vec<_>>(),
        [
            json!({ "timed_out": true, "output": "begun\n", "truncated": false, "bytes": 6 }),
            json!({ "timed_out": false, "output": "done\n", "truncated": false, "bytes": 5 }),
        ]
    );
}

#[test]
fn an_extension_works_on_after_a_call_that_ran_out_of_memory() {
    let fixture = TestFixture::new("extension-memory");
    install_tool(
        &fixture,
        "",
        "calls = (calls or 0) + 1\nlocal text = string.rep(\"x\", args.mib * 1024 * 1024)\nreturn calls .. \" calls, \" .. #text .. \" bytes\"",
    );

    let outputs = work(
        &fixture,
        &[
            json!({ "mib": 64 }),
            json!({ "mib": 600 }),
            json!({ "mib": 1 }),
        ],
    );

    assert!(
        outputs[0].contains("1 calls, 67108864 bytes"),
        "{outputs:?}"
    );
    assert!(outputs[1].contains("memory limit"), "{outputs:?}");
    assert!(outputs[2].contains("1 calls, 1048576 bytes"), "{outputs:?}");
}

#[test]
fn a_page_with_much_markup_before_its_article_is_read_to_the_end() {
    let fixture = TestFixture::new("web-fetch-large-page");
    let web = MockWebBackendServer::start(|request| {
        let hop = request.path.trim_start_matches("/hop/").parse::<usize>();
        match hop {
            Ok(hop) if hop > 0 => WebReply::raw_json(302, "")
                .with_header("location", &format!("/hop/{}", hop - 1)),
            _ => WebReply::raw_json(
                200,
                format!(
                    "<html><head><script>{}</script></head><body><p>The article itself</p></body></html>",
                    "var x = 1;".repeat(200_000)
                ),
            )
            .with_header("content-type", "text/html"),
        }
    });

    let outputs = call_tools(
        &fixture,
        &[
            (
                "web_fetch",
                json!({ "url": format!("{}/hop/15", web.base_url()) }),
            ),
            (
                "web_fetch",
                json!({ "url": format!("{}/hop/0", web.base_url()), "max_bytes": 2048 }),
            ),
        ],
    );

    let whole = parse_output(&outputs[0]);
    assert_eq!(whole["text"], "The article itself", "{whole}");
    assert_eq!(whole["complete"], true, "{whole}");
    let cut = parse_output(&outputs[1]);
    assert_eq!(cut["complete"], false, "{cut}");
    assert!(
        cut["note"].as_str().unwrap().contains("first 2048 bytes"),
        "{cut}"
    );
    let saved = fs::read_to_string(Path::new(cut["output_file"].as_str().unwrap())).unwrap();
    assert!(saved.contains("The article itself"), "{cut}");
}

fn slow_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            thread::spawn(move || {
                let mut request = [0; 4096];
                let read = stream.read(&mut request).unwrap_or(0);
                if request[..read].starts_with(b"GET /silent") {
                    thread::sleep(Duration::from_secs(20));
                    return;
                }
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\ncontent-type: text/plain\r\ncontent-length: 8\r\nconnection: close\r\n\r\n",
                );
                for byte in b"arrived!" {
                    thread::sleep(Duration::from_millis(200));
                    let _ = stream.write_all(&[*byte]);
                }
            });
        }
    });
    format!("http://{address}")
}

#[test]
fn a_page_may_take_long_while_it_keeps_coming_but_not_when_nothing_comes() {
    let fixture = TestFixture::new("extension-slow-page");
    install_tool(
        &fixture,
        "\"fetch\"",
        "return fetch(args.url, { timeout_seconds = 1 }).body",
    );
    let server = slow_server();

    let outputs = work(
        &fixture,
        &[
            json!({ "url": format!("{server}/slow") }),
            json!({ "url": format!("{server}/silent") }),
        ],
    );

    assert!(outputs[0].contains("arrived!"), "{outputs:?}");
    assert!(
        outputs[1].contains("nothing arrived for 1 s"),
        "{outputs:?}"
    );
}

async fn acp_with_work_calls(
    fixture: &TestFixture,
    calls: &[(&str, Value)],
) -> (MockLlmServer, lh_e2e::acp_client::AcpClient) {
    let turns = calls
        .iter()
        .map(|(call_id, args)| MockTurnReply::ToolCall {
            call_id: (*call_id).to_owned(),
            name: "work".to_owned(),
            args: args.clone(),
        })
        .chain(calls.iter().map(|_| MockTurnReply::Text {
            text: "finished".to_owned(),
            delay_ms: 0,
        }))
        .collect();
    let server = MockLlmServer::start(turns, "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    fixture
        .configure_scoped_async(
            "approval.mode",
            "yolo",
            lh_core::api::config::WriteScope::Project,
        )
        .await;
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    (server, client)
}

fn prompt(session: &str) -> Value {
    json!({ "sessionId": session, "prompt": [{ "type": "text", "text": "work" }] })
}

#[tokio::test]
async fn sessions_of_one_process_use_an_extension_at_the_same_time() {
    let fixture = TestFixture::new("extension-two-sessions");
    let waiting = Arc::new(AtomicBool::new(false));
    let released = Arc::new(AtomicBool::new(false));
    let web = MockWebBackendServer::start({
        let (waiting, released) = (Arc::clone(&waiting), Arc::clone(&released));
        move |request| {
            if request.path == "/second" {
                released.store(true, Ordering::SeqCst);
                return WebReply::raw_json(200, "second page");
            }
            waiting.store(true, Ordering::SeqCst);
            let deadline = Instant::now() + Duration::from_secs(5);
            tokio::task::block_in_place(|| {
                while !released.load(Ordering::SeqCst) && Instant::now() < deadline {
                    thread::sleep(Duration::from_millis(10));
                }
            });
            WebReply::raw_json(
                200,
                format!("second came: {}", released.load(Ordering::SeqCst)),
            )
        }
    });
    install_tool(&fixture, "\"fetch\"", "return fetch(args.url).body");
    let page = |name: &str| json!({ "url": format!("{}/{name}", web.base_url()) });
    let (server, mut client) = acp_with_work_calls(
        &fixture,
        &[
            ("call-first", page("first")),
            ("call-second", page("second")),
        ],
    )
    .await;
    let first = client.new_session(&fixture.root).await;
    let second = client.new_session(&fixture.root).await;

    client.begin_call("session/prompt", prompt(&first)).await;
    while !waiting.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    client.begin_call("session/prompt", prompt(&second)).await;
    server
        .wait_for_requests_async(4, Duration::from_secs(10))
        .await;

    let outputs = ["call-first", "call-second"].map(|call_id| tool_output(&server, call_id));
    assert!(outputs[0].contains("second came: true"), "{outputs:?}");
    assert!(outputs[1].contains("second page"), "{outputs:?}");
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn cancelling_ends_an_extension_that_computes_without_an_end() {
    let fixture = TestFixture::new("extension-endless");
    install_tool(&fixture, "\"log\"", "log(\"computing\")\nwhile true do end");
    let (_server, mut client) = acp_with_work_calls(&fixture, &[("call-endless", json!({}))]).await;
    let session = client.new_session(&fixture.root).await;

    let pending = client.begin_call("session/prompt", prompt(&session)).await;
    client
        .wait_for_update(
            |message| message["params"]["update"]["toolCallId"] == "call-endless",
            |_, _| json!({}),
        )
        .await;
    let started = Instant::now();
    client
        .notify("session/cancel", json!({ "sessionId": session }))
        .await;
    let response = client
        .wait_response(pending, Duration::from_secs(10), |_, _| json!({}))
        .await;

    assert_eq!(response["result"]["stopReason"], "cancelled");
    assert!(started.elapsed() < Duration::from_secs(2));
    let _ = client.child.kill().await;
}
