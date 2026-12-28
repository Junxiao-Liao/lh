use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, request_tool_names, tool_output};
use serde_json::Value;

pub(crate) fn enable_backend(fixture: &TestFixture, name: &str, settings: &[&str]) {
    let install = fixture.run_lh(&["install", &format!("official:{name}")]);
    assert!(
        install.status.success(),
        "install {name}: {}",
        String::from_utf8_lossy(&install.stderr)
    );
    let mut args = vec!["ext", "enable", name];
    for setting in settings {
        args.extend(["--set", setting]);
    }
    let enabled = fixture.run_lh(&args);
    assert!(
        enabled.status.success(),
        "enable {name}: {}",
        String::from_utf8_lossy(&enabled.stderr)
    );
}

pub(crate) fn call_tools(fixture: &TestFixture, calls: &[(&str, Value)]) -> Vec<String> {
    call_tools_with_environment(fixture, calls, &[])
}

pub(crate) fn call_tools_with_environment(
    fixture: &TestFixture,
    calls: &[(&str, Value)],
    environment: &[(&str, &str)],
) -> Vec<String> {
    let call_id = |index: usize| format!("call-{index}");
    let mut turns: Vec<MockTurnReply> = calls
        .iter()
        .enumerate()
        .map(|(index, (name, args))| MockTurnReply::ToolCall {
            call_id: call_id(index),
            name: (*name).to_owned(),
            args: args.clone(),
        })
        .collect();
    turns.push(MockTurnReply::Text {
        text: "tools called".to_owned(),
        delay_ms: 0,
    });
    let server = MockLlmServer::start(turns, "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let output = fixture.run_exec_raw(
        &["--json", "--allow-mutations", "call the web tools"],
        None,
        environment,
    );
    assert!(output.status.success(), "{output:?}");
    (0..calls.len())
        .map(|index| tool_output(&server, &call_id(index)))
        .collect()
}

pub(crate) fn offered_tools(fixture: &TestFixture, environment: &[(&str, &str)]) -> Vec<String> {
    let server = MockLlmServer::start_texts(vec![MockTurnReply::Text {
        text: "ready".to_owned(),
        delay_ms: 0,
    }]);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let output = fixture.run_exec_raw(&["--json", "list the tools"], None, environment);
    assert!(output.status.success(), "{output:?}");
    request_tool_names(&server.captured_json_requests()[0])
}

pub(crate) fn parse_output(output: &str) -> Value {
    let body = output.split_once("\n\n").map_or(output, |(_, body)| body);
    let mut values = serde_json::Deserializer::from_str(body).into_iter::<Value>();
    let mut fields = values.next().expect(output).expect(output);
    if let Some(text) = body[values.byte_offset()..].strip_prefix("\n\n") {
        fields["text"] = text.into();
    }
    fields
}
