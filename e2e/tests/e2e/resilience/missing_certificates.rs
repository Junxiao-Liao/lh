use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};

#[test]
fn missing_certificates_do_not_stop_requests_without_tls() {
    let fixture = TestFixture::new("missing-certificates");
    let server = MockLlmServer::start_texts(vec![MockTurnReply::Text {
        text: "the answer".to_owned(),
        delay_ms: 0,
    }]);
    fixture.configured_mock_server(&server.base_url());
    let missing = fixture.root.join("missing");
    let missing = missing.to_str().unwrap();
    let output = fixture.run_exec_raw(
        &["question"],
        None,
        &[("SSL_CERT_FILE", missing), ("SSL_CERT_DIR", missing)],
    );
    assert!(output.status.success(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("the answer"),
        "{output:?}"
    );
}
