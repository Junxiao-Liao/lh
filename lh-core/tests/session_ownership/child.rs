#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use lh_core::{
    bootstrap,
    provider::{ModelRequest, ModelResponse, Provider, ProviderError, ToolCall},
    store::{SessionId, TimestampMs},
    tools::{BashTool, ReviewError, ReviewRequest, Reviewer, Verdict},
};

use super::harness::ResponseStub;

pub(crate) async fn hold(root: &str, id: &str, signals: &str) {
    let id = SessionId::new(id).unwrap();
    let signals = Path::new(signals);
    fs::create_dir_all(signals).unwrap();
    let mut runner = bootstrap::open_runner(
        Path::new(root),
        bootstrap::open_project_database(Path::new(root)),
        &id,
        Box::new(ResponseStub::new("unused")),
        TimestampMs(1),
    )
    .await
    .unwrap();
    runner.submit("crash-input", TimestampMs(2)).await.unwrap();
    fs::write(signals.join("ready"), b"").unwrap();
    loop {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

pub(crate) async fn blocked(root: &str, id: &str, signals: &str) {
    let id = SessionId::new(id).unwrap();
    let signals = Path::new(signals);
    fs::create_dir_all(signals).unwrap();
    let stub = BlockStub {
        in_turn: signals.join("in-turn"),
        finish: signals.join("finish"),
    };
    let mut runner = bootstrap::open_runner(
        Path::new(root),
        bootstrap::open_project_database(Path::new(root)),
        &id,
        Box::new(stub),
        TimestampMs(1),
    )
    .await
    .unwrap();
    runner.submit("mid-turn", TimestampMs(2)).await.unwrap();
    fs::write(signals.join("ready"), b"").unwrap();
    let mut clock = 10;
    let _ = runner
        .run_turns(&mut || {
            clock += 1;
            TimestampMs(clock)
        })
        .await;
    fs::write(signals.join("finished"), b"").unwrap();
}

struct BlockStub {
    in_turn: PathBuf,
    finish: PathBuf,
}

#[async_trait::async_trait]
impl Provider for BlockStub {
    async fn complete(&mut self, _request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        fs::write(&self.in_turn, b"").unwrap();
        while !self.finish.exists() {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        Ok(ModelResponse {
            text: Some("blocked reply".into()),
            tool_calls: Vec::new(),
        })
    }
}

struct AllowAllReviewer;

#[async_trait::async_trait]
impl Reviewer for AllowAllReviewer {
    async fn review(&mut self, _request: &ReviewRequest<'_>) -> Result<Verdict, ReviewError> {
        Ok(Verdict::allow("stub reviewer"))
    }
}

pub(crate) struct ToolCallStub {
    pub(crate) command: String,
    pub(crate) called: PathBuf,
}

#[async_trait::async_trait]
impl Provider for ToolCallStub {
    async fn complete(&mut self, _request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        fs::write(&self.called, b"").unwrap();
        Ok(ModelResponse {
            text: None,
            tool_calls: vec![ToolCall {
                call_id: "call-1".into(),
                tool_name: "bash".into(),
                arguments: serde_json::json!({ "command": self.command }).to_string(),
            }],
        })
    }
}

pub(crate) async fn tool_crash(root: &str, id: &str, signals: &str) {
    let id = SessionId::new(id).unwrap();
    let signals = Path::new(signals);
    fs::create_dir_all(signals).unwrap();
    let stub = ToolCallStub {
        command: format!("sleep 1; touch {}", signals.join("marker").display()),
        called: signals.join("called"),
    };
    let mut runner = bootstrap::open_runner(
        Path::new(root),
        bootstrap::open_project_database(Path::new(root)),
        &id,
        Box::new(stub),
        TimestampMs(1),
    )
    .await
    .unwrap();
    runner.set_reviewer(Box::new(AllowAllReviewer));
    runner.register_tool(Box::new(BashTool::new(Path::new(root), id.as_str())));
    runner
        .submit("run the command", TimestampMs(2))
        .await
        .unwrap();
    fs::write(signals.join("ready"), b"").unwrap();
    let _ = runner.run_turns(&mut || TimestampMs(3)).await;
    loop {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
