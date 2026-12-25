use lh_core::api::session::SessionEvent;
use lh_core::api::tools::{Answer, QuestionAnswer, QuestionPrompt};
use tokio::sync::oneshot;

use crate::{
    app::background::LoadedBranch,
    models::{LoadedModelCatalog, ModelPickerTarget, ModelSlot},
    terminal::Input,
    ui::{HitTarget, ScrollZone},
};

#[derive(Clone, Debug)]
pub struct ConfigOpenTarget {
    pub route: crate::config::ConfigRoute,
    pub scope: lh_core::api::config::WriteScope,
    pub onboarding_entry_page: Option<crate::config::ConfigPageId>,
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
    ModelsLoaded {
        target: ModelPickerTarget,
        scope: lh_core::api::config::WriteScope,
        focus_effort: bool,
        catalog: LoadedModelCatalog,
    },
    ConfigModelSlotLoaded {
        slot: ModelSlot,
        scope: lh_core::api::config::WriteScope,
        catalog: LoadedModelCatalog,
    },
    OnboardingModelsLoaded {
        scope: lh_core::api::config::WriteScope,
        catalog: LoadedModelCatalog,
    },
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
    ConfigWritten(Result<String, String>),
    GrantRevoked(Result<(), String>),
    ModelSet {
        reference: String,
        scope: lh_core::api::config::WriteScope,
        result: Result<(), String>,
    },
    TreeLoaded {
        session: String,
        entries: Vec<lh_core::api::session::MessageEntry>,
        active_leaf: Option<lh_core::api::session::EntryOrdinal>,
    },
    Rewound {
        session: String,
        prefill: Option<String>,
        result: Result<RewoundTranscript, String>,
    },
    PlanLoaded {
        session: String,
        entries: Vec<lh_core::api::session::PlanEntry>,
    },
    PlanWritten(Result<(), String>),
    BtwReplied {
        session: String,
        reply: BtwReply,
    },
    ContextMeasured {
        session: String,
        model: String,
        usage: lh_core::api::session::ContextUsage,
        masked_outputs: Option<lh_core::api::session::MaskPlan>,
    },
    ContextLoaded {
        session: String,
        report: Result<Box<lh_core::api::session::ContextReport>, String>,
        totals: Option<Box<lh_core::api::session::UsageTotals>>,
    },
    TaskOutputLoaded {
        session: String,
        output: Result<crate::tasks::TaskOutput, String>,
    },
    CompactionRequested {
        session: String,
        result: Result<lh_core::api::session::CompactionOutcome, String>,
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
        direct_args: Option<String>,
    },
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
    DeepResearchFinished {
        session: String,
        result: Result<Box<lh_core::api::deep_research::DeepResearchOutcome>, String>,
    },
    ReadOnlyLoaded(ReadOnlySession),
    TrustPrompt {
        name: String,
        summary: String,
        answer: oneshot::Sender<bool>,
    },
    SessionOpened(Box<SessionOpened>),
    SubmitFailed {
        session: String,
        text: String,
        error: String,
    },
    ExportFinished(Result<std::path::PathBuf, String>),
}

pub struct ReadOnlySession {
    pub session: String,
    pub branch: LoadedBranch,
    pub model: String,
    pub as_child_view: bool,
    pub generation: u64,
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
        text: String,
    },
    OpenHistory,
    SideRequest {
        question: String,
        cancel: tokio_util::sync::CancellationToken,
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
    RunDeepResearch {
        launch: Box<lh_core::api::deep_research::DeepResearchLaunch>,
    },
    Reloaded,
}

#[derive(Clone, Debug)]
pub enum TurnOutcome {
    Completed(usize),
    Interrupted,
    Failed(String),
}
