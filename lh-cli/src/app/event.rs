use lh_core::api::dynamic_workflows::{DynamicWorkflowRunDetails, DynamicWorkflowRunOverview};
use lh_core::api::session::SessionEvent;
use lh_core::api::tools::{Answer, QuestionAnswer, QuestionPrompt};
use tokio::sync::oneshot;

use crate::{
    app::background::{LoadedBranch, LoadedTree},
    models::ModelCatalog,
    terminal::Input,
    ui::{HitTarget, ScrollZone},
};

#[derive(Clone, Debug)]
pub struct ConfigOpenTarget {
    pub route: crate::config::ConfigRoute,
    pub scope: lh_core::api::config::WriteScope,
    pub status_message: Option<String>,
}

pub enum Event {
    Input(Input),
    Engine(EngineMessage),
    MouseClick {
        target: HitTarget,
        is_double: bool,
    },
    MouseScroll {
        zone: Option<ScrollZone>,
        up: bool,
    },
    ScrollbarSet {
        zone: ScrollZone,
        offset: usize,
        max_offset: usize,
    },
    Tick,
}

pub enum EngineMessage {
    Session {
        session: String,
        event: SessionEvent,
    },
    TurnFinished {
        session: String,
        outcome: TurnOutcome,
        sandbox_summary: Option<String>,
    },
    Approval {
        request: crate::approval::ApprovalRequest,
        answer: oneshot::Sender<Answer>,
    },
    Question {
        prompt: QuestionPrompt,
        answer: oneshot::Sender<QuestionAnswer>,
    },
    SessionsLoaded(Vec<lh_core::api::session::SessionListing>),
    ModelsLoaded(ModelCatalog),
    ConfigLoaded {
        snapshot: Box<crate::config::ConfigSnapshot>,
        target: Option<ConfigOpenTarget>,
    },
    CustomProviderCreated {
        provider: String,
        saved_path: String,
        result: Result<(), String>,
    },
    StarterExtensionCreated {
        name: String,
        result: Result<String, String>,
    },
    ExtensionInstalled {
        name: String,
        result: Result<String, String>,
    },
    SubscriptionUrl {
        provider: String,
        url: Result<String, String>,
    },
    SubscriptionDone {
        provider: String,
        result: Result<(), String>,
    },
    CredentialStored {
        provider: String,
        result: Result<(), String>,
    },
    CredentialRemoved {
        provider: String,
        result: Result<(), String>,
    },
    ProvidersRefreshed(Vec<crate::login::ProviderChoice>),
    ConfigWritten(Result<Option<String>, String>),
    GrantRevoked(Result<(), String>),
    ModelSet {
        reference: String,
        scope: lh_core::api::config::WriteScope,
        result: Result<(), String>,
    },
    TreeLoaded(LoadedTree),
    Rewound {
        session: String,
        prefill: Option<String>,
        result: Result<RewoundTranscript, String>,
    },
    PlanLoaded(Result<Vec<lh_core::api::session::PlanEntry>, String>),
    PlanWritten(Result<(), String>),
    BtwReplied {
        session: String,
        reply: BtwReply,
    },
    ContextMeasured {
        session: String,
        model: String,
        measured: MeasuredContext,
    },
    ContextLoaded {
        report: Result<Box<lh_core::api::session::ContextReport>, String>,
        totals: Option<Box<lh_core::api::session::UsageTotals>>,
    },
    TaskOutputLoaded {
        session: String,
        output: Result<crate::tasks::TaskOutput, String>,
    },
    TaskOutputRefreshed(crate::tasks::TaskOutput),
    CompactionRequested {
        session: String,
        result: Result<lh_core::api::session::CompactionOutcome, String>,
    },
    GoalAnswered {
        session: String,
        result: Result<Option<String>, String>,
    },
    FilesLoaded {
        request_id: u64,
        session: String,
        prefix: String,
        files: Vec<String>,
    },
    AgentsLoaded {
        agents: Vec<lh_core::api::agents::CatalogEntry>,
        direct_args: Option<String>,
    },
    DynamicWorkflowsLoaded {
        files: Vec<lh_core::api::dynamic_workflows::DynamicWorkflowFile>,
        runs: Vec<DynamicWorkflowRunOverview>,
        direct_args: Option<String>,
    },
    DynamicWorkflowRunsRefreshed {
        session: String,
        runs: Vec<DynamicWorkflowRunOverview>,
    },
    DynamicWorkflowRunLoaded {
        session: String,
        result: Result<Box<DynamicWorkflowRunDetails>, String>,
    },
    DynamicWorkflowRunRefreshed {
        session: String,
        run: Box<DynamicWorkflowRunDetails>,
    },
    DynamicWorkflowScriptSaved(Result<std::path::PathBuf, String>),
    SkillsLoaded(lh_core::api::skills::SkillCatalog),
    SkillLoaded {
        session: String,
        name: String,
        args: String,
        typed: Option<String>,
        skill: Option<lh_core::api::skills::SkillDocument>,
    },
    SubtaskFinished {
        session: String,
        result: Result<Box<lh_core::api::session::SubtaskOutcome>, String>,
    },
    DynamicWorkflowFinished {
        session: String,
        result: Result<lh_core::api::dynamic_workflows::DynamicWorkflowOutcome, String>,
    },
    ReadOnlyLoaded(Result<ReadOnlySession, String>),
    TrustPrompt {
        name: String,
        details: crate::approval::ActionDetails,
        answer: oneshot::Sender<bool>,
    },
    SessionOpened(Box<SessionOpened>),
    ExtensionsReloaded(Box<ExtensionsReloaded>),
    StoppedToFork {
        session: String,
    },
    SessionCopied {
        source: String,
        may_leave_work: bool,
        result: Result<String, String>,
    },
    SubmitFailed {
        session: String,
        text: String,
        error: String,
    },
    ExportFinished(Result<std::path::PathBuf, String>),
    CpuProfileFinished(lh_core::api::cpu_profile::CpuProfileOutcome),
}

pub struct ExtensionsReloaded {
    pub result: Result<crate::startup::LoadedRuntime, String>,
    pub applied: Option<(String, super::state::ToastKind)>,
}

pub struct ReadOnlySession {
    pub session: String,
    pub branch: LoadedBranch,
    pub model: String,
    pub as_child_view: bool,
    pub generation: u64,
}

pub struct MeasuredContext {
    pub usage: Option<lh_core::api::session::ContextUsage>,
    pub effort_levels: Vec<String>,
    pub masked_outputs: Option<lh_core::api::session::MaskPlan>,
}

pub struct RewoundTranscript {
    pub branch: LoadedBranch,
    pub plan: Vec<lh_core::api::session::PlanEntry>,
}

pub enum BtwReply {
    Text(String),
    Restarted,
    Finished(Result<lh_core::api::session::SideAnswer, String>),
}

pub struct SessionOpened {
    pub id: String,
    pub result: Result<crate::engine::SessionBridge, String>,
}

pub enum PendingSessionAction {
    Submit {
        message: lh_core::api::session::UserMessage,
    },
    OpenHistory,
    SideRequest {
        question: String,
        cancel: tokio_util::sync::CancellationToken,
    },
    RunGoalCommand {
        args: String,
    },
    RunSubtask {
        agent: String,
        task: String,
    },
    RunDynamicWorkflow {
        name: String,
        path: std::path::PathBuf,
        origin: lh_core::api::dynamic_workflows::DynamicWorkflowOrigin,
        arguments: String,
    },
    Reloaded,
}

#[derive(Clone, Debug)]
pub enum TurnOutcome {
    Completed,
    Interrupted,
    Failed(String),
}
