use std::{
    future::Future,
    sync::{Arc, Mutex, PoisonError, atomic::AtomicBool},
    time::Duration,
};

use lh_core::{
    api::{
        config::WriteScope,
        dynamic_workflows::{
            DynamicWorkflowOrigin, DynamicWorkflowOutcome, DynamicWorkflowRunDetails,
            DynamicWorkflowRunId,
        },
        extensions::FailClosedTrust,
        models::ModelReference,
        session::{
            DynamicWorkflowRequest, EventSink, NativeDelegation, SessionCapabilities, SessionEvent,
            SessionRunner,
        },
        storage::{SessionId, TimestampMs},
        tools::{
            FailClosedReviewer, LongCommands, ToolRegistry, UnavailableAnswerer, UnavailableAsker,
        },
    },
    bootstrap::{WorkspaceRuntime, WorkspaceRuntimeConfig},
};
use lh_e2e::{
    failure_details::show,
    fixtures::{TestFixture, hours_ago_ms, isolated_env_pairs, isolated_env_removals},
    mock_llm::MockTurnReply,
};
use serde_json::Value;

pub(super) const SESSION: &str = "workflow-session";
const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Default)]
pub(super) struct SeenEvents(Mutex<Vec<String>>);

impl SeenEvents {
    pub(super) fn lines(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(super) async fn wait_for(&self, line: &str) {
        let seen = async {
            while !self.lines().iter().any(|seen| seen == line) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        if tokio::time::timeout(PATIENCE, seen).await.is_err() {
            panic!("no event {line:?}: {:#?}", self.lines());
        }
    }
}

impl EventSink for SeenEvents {
    fn emit(&self, event: SessionEvent) {
        let line = match event {
            SessionEvent::DynamicWorkflowPhaseStarted { dynamic_workflow } => {
                format!("phase {}", dynamic_workflow.phase.unwrap_or_default())
            }
            SessionEvent::DynamicWorkflowAgentUpdated { agent, .. } => {
                format!("{} {}", agent.label, agent.state.as_str())
            }
            SessionEvent::DynamicWorkflowCompleted {
                dynamic_workflow, ..
            } => format!("run {}", dynamic_workflow.state.as_str()),
            _ => return,
        };
        show("workflow event", &line);
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(line);
    }
}

pub(super) struct OpenedSession {
    pub runner: SessionRunner,
    pub events: Arc<SeenEvents>,
    runtime: WorkspaceRuntime,
}

impl OpenedSession {
    async fn open(fixture: &TestFixture) -> Self {
        let runtime = WorkspaceRuntime::open(WorkspaceRuntimeConfig {
            workspace_root: fixture.root.clone(),
            home: fixture.home.clone(),
            explicit_extensions: &[],
            frontend_keys: Vec::new(),
            trust: &FailClosedTrust,
            interrupt: Arc::new(AtomicBool::new(false)),
            now: TimestampMs(hours_ago_ms(0)),
        })
        .await
        .unwrap();
        let events = Arc::new(SeenEvents::default());
        let provider = runtime
            .provider_factory()
            .resolve(&ModelReference::parse("mock/m1").unwrap())
            .unwrap()
            .provider;
        let capabilities = SessionCapabilities {
            provider,
            reviewer: Arc::new(FailClosedReviewer),
            answerer: Arc::new(UnavailableAnswerer),
            asker: Arc::new(UnavailableAsker),
            tools: ToolRegistry::new(),
            extensions: None,
            current_dir: Some(fixture.root.clone()),
            events: Arc::clone(&events) as Arc<dyn EventSink>,
            model: "mock/m1".to_owned(),
            thinking: 0.0,
            configuration: runtime.shared_configuration(),
            apply_provider: None,
            apply_model: None,
            provider_factory: Some(runtime.provider_factory().clone()),
            native_delegation: NativeDelegation::Enabled,
            long_commands: LongCommands::StopAtLimit,
        };
        let runner = Box::pin(runtime.open_runner(
            &SessionId::new(SESSION).unwrap(),
            capabilities,
            TimestampMs(hours_ago_ms(0)),
        ))
        .await
        .unwrap();
        Self {
            runner,
            events,
            runtime,
        }
    }

    pub(super) async fn run(&self, script: &str, budget: Option<u64>) -> DynamicWorkflowOutcome {
        self.start(script, budget, None).await
    }

    pub(super) async fn resume(
        &self,
        run_id: &DynamicWorkflowRunId,
        budget: Option<u64>,
    ) -> DynamicWorkflowOutcome {
        self.start("", budget, Some(run_id.clone())).await
    }

    async fn start(
        &self,
        script: &str,
        budget_tokens: Option<u64>,
        resume: Option<DynamicWorkflowRunId>,
    ) -> DynamicWorkflowOutcome {
        let request = DynamicWorkflowRequest {
            name: "flow".to_owned(),
            origin: DynamicWorkflowOrigin::User,
            script: script.to_owned(),
            arguments: Value::Null,
            budget_tokens,
            resume,
        };
        let run = Box::pin(
            self.runner
                .run_dynamic_workflow(request, TimestampMs(hours_ago_ms(0))),
        );
        let outcome = tokio::time::timeout(PATIENCE, run)
            .await
            .unwrap_or_else(|_| panic!("the run did not end: {:#?}", self.events.lines()))
            .unwrap();
        show(
            "workflow result",
            &outcome.result.clone().unwrap_or_default(),
        );
        outcome
    }

    pub(super) async fn details(&self, run_id: &DynamicWorkflowRunId) -> DynamicWorkflowRunDetails {
        self.runner
            .dynamic_workflow_run(run_id)
            .await
            .unwrap()
            .unwrap()
    }

    async fn close(self) {
        Box::pin(self.runner.end_session()).await;
        self.runtime.close_extensions().await;
    }
}

pub(super) fn text(text: &str) -> MockTurnReply {
    MockTurnReply::Text {
        text: text.to_owned(),
        delay_ms: 0,
    }
}

pub(super) fn prepared_fixture(tag: &str, base_url: &str) -> TestFixture {
    let fixture = TestFixture::new(tag);
    fixture.configured_mock_server(base_url);
    fixture.configure_scoped_value("approval.mode", "yolo", WriteScope::Project);
    fixture
}

pub(super) fn result_json(outcome: &DynamicWorkflowOutcome) -> Value {
    let result = outcome.result.as_deref().unwrap_or_default();
    serde_json::from_str(result).unwrap_or_else(|error| panic!("{error}: {result}"))
}

pub(super) fn agent_states(details: &DynamicWorkflowRunDetails) -> Vec<String> {
    details
        .phases
        .iter()
        .flat_map(|phase| {
            phase.agents.iter().map(|agent| {
                format!(
                    "{}/{} {}",
                    phase.name.as_deref().unwrap_or("-"),
                    agent.summary.label,
                    agent.summary.state.as_str()
                )
            })
        })
        .collect()
}

pub(super) async fn in_opened_session<Work, Running>(fixture: &TestFixture, work: Work)
where
    Work: FnOnce(Arc<OpenedSession>) -> Running,
    Running: Future<Output = ()>,
{
    let isolated = isolated_env_removals()
        .into_iter()
        .map(|key| (key, None))
        .chain(
            isolated_env_pairs(&fixture.home)
                .into_iter()
                .map(|(key, value)| (key.to_owned(), Some(value))),
        )
        .collect::<Vec<_>>();
    let opened = async {
        let session = Arc::new(Box::pin(OpenedSession::open(fixture)).await);
        work(Arc::clone(&session)).await;
        let session = Arc::into_inner(session).unwrap_or_else(|| panic!("session still in use"));
        Box::pin(session.close()).await;
    };
    Box::pin(temp_env::async_with_vars(isolated, opened)).await;
}
