#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use lh_core::{
    provider::{ModelRequest, ModelResponse, Provider, ProviderError},
    session_runner::{RunnerError, SessionRunner},
    session_store::{SessionId, TimestampMs},
};

use super::harness::ResponseStub;

pub(crate) fn hold(sessions: &str, id: &str, signals: &str) {
    let id = SessionId::new(id).unwrap();
    let signals = Path::new(signals);
    fs::create_dir_all(signals).unwrap();
    let mut runner = SessionRunner::open(
        Path::new(sessions),
        &id,
        Box::new(ResponseStub::new("unused")),
        TimestampMs(1),
    )
    .unwrap();
    runner.submit("crash-input", TimestampMs(2)).unwrap();
    fs::write(signals.join("ready"), b"").unwrap();
    loop {
        thread::sleep(Duration::from_millis(100));
    }
}

pub(crate) fn probe(sessions: &str, id: &str, signals: &str) {
    let id = SessionId::new(id).unwrap();
    let signals = Path::new(signals);
    fs::create_dir_all(signals).unwrap();
    let outcome = match SessionRunner::open(
        Path::new(sessions),
        &id,
        Box::new(ResponseStub::new("unused")),
        TimestampMs(1),
    ) {
        Err(RunnerError::Busy { .. }) => "busy",
        Ok(mut runner) => match runner.submit("probe-input", TimestampMs(2)) {
            Ok(_) => "owned",
            Err(_) => "submit-failed",
        },
        Err(_) => "open-failed",
    };
    fs::write(signals.join("result"), outcome).unwrap();
    loop {
        thread::sleep(Duration::from_millis(100));
    }
}

pub(crate) fn blocked(sessions: &str, id: &str, signals: &str) {
    let id = SessionId::new(id).unwrap();
    let signals = Path::new(signals);
    fs::create_dir_all(signals).unwrap();
    let stub = BlockStub {
        in_turn: signals.join("in-turn"),
        finish: signals.join("finish"),
    };
    let mut runner =
        SessionRunner::open(Path::new(sessions), &id, Box::new(stub), TimestampMs(1)).unwrap();
    runner.submit("mid-turn", TimestampMs(2)).unwrap();
    fs::write(signals.join("ready"), b"").unwrap();
    let mut clock = 10;
    let _ = runner.run_turns(&mut || {
        clock += 1;
        TimestampMs(clock)
    });
    fs::write(signals.join("finished"), b"").unwrap();
}

struct BlockStub {
    in_turn: PathBuf,
    finish: PathBuf,
}

impl Provider for BlockStub {
    fn complete(&mut self, _request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        fs::write(&self.in_turn, b"").unwrap();
        while !self.finish.exists() {
            thread::sleep(Duration::from_millis(25));
        }
        Ok(ModelResponse {
            text: "blocked reply".into(),
        })
    }
}
