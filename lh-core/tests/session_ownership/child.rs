#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use lh_core::NullEventSink;
use lh_core::{
    bootstrap,
    testing::provider::{ModelRequest, ModelResponse, Provider, ProviderError, ToolCall},
    testing::session::turn_loop::SessionCapabilities,
    testing::store::{SessionId, TimestampMs},
    testing::tools::{
        FailClosedReviewer, ReviewError, ReviewRequest, Reviewer, ToolRegistry,
        UnavailableAnswerer, Verdict,
    },
};

use super::harness::ResponseStub;

pub(crate) async fn hold(root: &str, id: &str, signals: &str) {
    let id = SessionId::new(id).unwrap();
    let signals = Path::new(signals);
    fs::create_dir_all(signals).unwrap();
    let runner = bootstrap::open_runner(
        Path::new(root),
        bootstrap::open_project_database(Path::new(root)),
        &id,
        SessionCapabilities {
            provider: Arc::new(ResponseStub::new("unused")),
            reviewer: Arc::new(FailClosedReviewer),
            answerer: Arc::new(UnavailableAnswerer),
            asker: Arc::new(lh_core::UnavailableAsker),
            tools: ToolRegistry::new(),
            extensions: None,
            events: Arc::new(NullEventSink),
            model: "stub".to_owned(),
            thinking: 0.0,
            configuration: lh_core::SharedConfiguration::new(lh_core::Configuration::default()),
            catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&std::env::temp_dir().join("lh-absent-catalog"))),
            apply_provider: None,
            apply_model: None,
            provider_factory: None,
        },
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
    let runner = bootstrap::open_runner(
        Path::new(root),
        bootstrap::open_project_database(Path::new(root)),
        &id,
        SessionCapabilities {
            provider: Arc::new(stub),
            reviewer: Arc::new(FailClosedReviewer),
            answerer: Arc::new(UnavailableAnswerer),
            asker: Arc::new(lh_core::UnavailableAsker),
            tools: ToolRegistry::new(),
            extensions: None,
            events: Arc::new(NullEventSink),
            model: "stub".to_owned(),
            thinking: 0.0,
            configuration: lh_core::SharedConfiguration::new(lh_core::Configuration::default()),
            catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&std::env::temp_dir().join("lh-absent-catalog"))),
            apply_provider: None,
            apply_model: None,
            provider_factory: None,
        },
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
    async fn complete(&self, _request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        fs::write(&self.in_turn, b"").unwrap();
        while !self.finish.exists() {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        Ok(ModelResponse {
            text: Some("blocked reply".into()),
            tool_calls: Vec::new(),
            usage: None,
            ..Default::default()
        })
    }
}

struct AllowAllReviewer;

#[async_trait::async_trait]
impl Reviewer for AllowAllReviewer {
    async fn review(&self, _request: &ReviewRequest<'_>) -> Result<Verdict, ReviewError> {
        Ok(Verdict::allow("stub reviewer"))
    }
}

pub(crate) struct ToolCallStub {
    pub(crate) command: String,
    pub(crate) called: PathBuf,
}

#[async_trait::async_trait]
impl Provider for ToolCallStub {
    async fn complete(&self, _request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        fs::write(&self.called, b"").unwrap();
        Ok(ModelResponse {
            text: None,
            tool_calls: vec![ToolCall {
                call_id: "call-1".into(),
                tool_name: "bash".into(),
                arguments: serde_json::json!({ "command": self.command }).to_string(),
            }],
            usage: None,
            ..Default::default()
        })
    }
}

pub(crate) async fn tool_crash(root: &str, id: &str, signals: &str) {
    let id = SessionId::new(id).unwrap();
    let signals = Path::new(signals);
    fs::create_dir_all(signals).unwrap();
    let config_home = signals.join("config-home");
    fs::create_dir_all(&config_home).unwrap();
    let mut writer = bootstrap::open_configuration_writer(
        bootstrap::open_project_database(Path::new(root)),
        bootstrap::open_user_database(&config_home),
        Vec::new(),
    )
    .await
    .unwrap();
    writer
        .set("approval.mode", "auto", lh_core::WriteScope::Project, TimestampMs(0))
        .await
        .unwrap();
    let configuration = lh_core::SharedConfiguration::new(writer.configuration().clone());
    let command = if cfg!(windows) {
        format!(
            "Start-Sleep 1; $null = New-Item -ItemType File -Force -Path '{}'",
            signals.join("marker").display()
        )
    } else {
        format!("sleep 1; touch {}", signals.join("marker").display())
    };
    let stub = ToolCallStub {
        command,
        called: signals.join("called"),
    };
    let tools = ToolRegistry::new();
    let runner = bootstrap::open_runner(
        Path::new(root),
        bootstrap::open_project_database(Path::new(root)),
        &id,
        SessionCapabilities {
            provider: Arc::new(stub),
            reviewer: Arc::new(AllowAllReviewer),
            answerer: Arc::new(UnavailableAnswerer),
            asker: Arc::new(lh_core::UnavailableAsker),
            tools,
            extensions: None,
            events: Arc::new(NullEventSink),
            model: "stub".to_owned(),
            thinking: 0.0,
            configuration,
            catalog: bootstrap::open_catalog_store(&bootstrap::open_user_database(&std::env::temp_dir().join("lh-absent-catalog"))),
            apply_provider: None,
            apply_model: None,
            provider_factory: None,
        },
        TimestampMs(1),
    )
    .await
    .unwrap();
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
