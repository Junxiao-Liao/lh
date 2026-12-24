#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "stress_and_leaks/concurrency.rs"]
mod concurrency;
#[path = "stress_and_leaks/leaks.rs"]
mod leaks;
#[path = "stress_and_leaks/signals.rs"]
mod signals;

use std::process::{Command, Output, Stdio};

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::MockLlmServer;
use serde_json::Value;

pub(crate) fn exec_command(fixture: &TestFixture, lease_policy: &str, prompt: &str) -> Command {
    let mut command = fixture.command(&["exec", "--json", "--allow-mutations", prompt]);
    command
        .env("LH_DB_LEASE_POLICY", lease_policy)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

pub(crate) fn run_exec_command(mut command: Command) -> Output {
    command
        .output()
        .unwrap_or_else(|error| panic!("failed to run lh exec: {error}"))
}

pub(crate) fn configure_mock(fixture: &TestFixture, server: &MockLlmServer) {
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
}

pub(crate) fn assert_successful_json(output: &Output) -> Value {
    assert_eq!(
        output.status.code(),
        Some(0),
        "exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}
