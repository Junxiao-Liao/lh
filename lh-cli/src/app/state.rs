use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
};

use lh_core::{Answer, SessionEvent};
use tokio::sync::oneshot;

use crate::{
    approval::ApprovalView,
    composer::{Editor, Menu},
    config::{AcpAgentSummary, ConfigSurface, ExtensionSummary},
    diff::Diff,
    keymap::Keymap,
    login::LoginFlow,
    models::{LoadedModelCatalog, ModelEffortPicker, ModelPickerTarget, ModelSlot},
    sessions::{SessionPicker, Tabs},
    terminal::ScreenSelection,
    theme::Theme,
    transcript::{DragSelection, Transcript},
    tree::TreeState,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub expires_at_ms: Option<u64>,
}

impl Toast {
    pub fn temporary(text: impl Into<String>, kind: ToastKind, duration_ms: u64) -> Self {
        let now = crate::engine::now_ms().0.max(0) as u64;
        Self {
            text: text.into(),
            kind,
            expires_at_ms: Some(now.saturating_add(duration_ms)),
        }
    }

    pub fn sticky(text: impl Into<String>, kind: ToastKind) -> Self {
        Self {
            text: text.into(),
            kind,
            expires_at_ms: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ConfigOpenTarget {
    pub route: crate::config::ConfigRoute,
    pub scope: lh_core::WriteScope,
    pub onboarding_entry_page: Option<crate::config::ConfigPageId>,
    pub status_message: Option<String>,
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
    SessionsLoaded(Vec<lh_core::SessionListing>),
    ModelsLoaded {
        target: ModelPickerTarget,
        scope: lh_core::WriteScope,
        focus_effort: bool,
        catalog: LoadedModelCatalog,
    },
    ConfigModelSlotLoaded {
        slot: ModelSlot,
        scope: lh_core::WriteScope,
        catalog: LoadedModelCatalog,
    },
    OnboardingModelsLoaded {
        scope: lh_core::WriteScope,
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
        scope: lh_core::WriteScope,
        result: Result<(), String>,
    },
    ModelWindowLoaded {
        session: String,
        window: Option<u64>,
    },
    HistoryLoaded {
        session: String,
        blocks: Vec<crate::transcript::Block>,
    },
    TreeLoaded {
        session: String,
        entries: Vec<lh_core::MessageEntry>,
        active_leaf: Option<lh_core::EntryOrdinal>,
    },
    Rewound {
        session: String,
        prefill: Option<String>,
        result: Result<(), String>,
    },
    PlanLoaded {
        session: String,
        entries: Vec<lh_core::PlanEntry>,
    },
    PlanWritten(Result<(), String>),
    BtwDelta {
        session: String,
        text: String,
    },
    BtwFinished {
        session: String,
        result: Result<lh_core::SideAnswer, String>,
    },
    ContextLoaded {
        session: String,
        report: Result<Box<lh_core::ContextReport>, String>,
        totals: Option<Box<lh_core::UsageTotals>>,
    },
    TaskOutputLoaded {
        session: String,
        output: Result<crate::tasks::TaskOutput, String>,
    },
    CompactionRequested {
        session: String,
        result: Result<lh_core::CompactionOutcome, String>,
    },
    FilesLoaded {
        request_id: u64,
        session: String,
        prefix: String,
        files: Vec<String>,
    },
    MemoryPresence {
        session: String,
        present: bool,
    },
    AgentsLoaded {
        agents: Vec<lh_core::CatalogEntry>,
        direct_args: Option<String>,
    },
    WorkflowsLoaded {
        files: Vec<lh_core::WorkflowFile>,
        direct_args: Option<String>,
    },
    SkillsLoaded(lh_core::SkillCatalog),
    SkillLoaded {
        session: String,
        name: String,
        args: String,
        typed: Option<String>,
        skill: Option<lh_core::SkillDocument>,
    },
    SubtaskFinished {
        session: String,
        result: Result<Box<lh_core::SubtaskOutcome>, String>,
    },
    WorkflowFinished {
        session: String,
        result: Result<lh_core::WorkflowOutcome, String>,
    },
    ResearchFinished {
        session: String,
        result: Result<Box<lh_core::ResearchOutcome>, String>,
    },
    ReadOnlyLoaded {
        session: String,
        blocks: Vec<crate::transcript::Block>,
        model: String,
    },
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
}

pub struct SessionOpened {
    pub id: String,
    pub result: Result<crate::engine::SessionBridge, String>,
    pub after: PendingSessionAction,
}

pub enum PendingSessionAction {
    Submit {
        text: String,
    },
    OpenHistory,
    LoadMemoryPresence,
    SideRequest {
        question: String,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    },
    RunSubtask {
        backend: String,
        agent: String,
        task: String,
    },
    RunWorkflow {
        name: String,
        path: std::path::PathBuf,
        origin: lh_core::WorkflowOrigin,
        arguments: String,
    },
    RunResearch {
        launch: Box<lh_core::ResearchLaunch>,
    },
    Reloaded,
}

#[derive(Clone, Debug)]
pub enum TurnOutcome {
    Completed(usize),
    Interrupted,
    Failed(String),
}

pub struct SessionState {
    pub id: String,
    pub transcript: Transcript,
    pub composer: Editor,
    pub menu: Option<Menu>,
    pub running_turn: bool,
    pub queued: usize,
    pub turn_started_ms: Option<i64>,
    pub model: String,
    pub read_only: bool,
    pub generation: GenerationStats,
    pub ctx_used: Option<u64>,
    pub ctx_window: Option<u64>,
    pub last_cache_hit: Option<f64>,
    pub has_request: bool,
    pub tasks: Vec<lh_core::TaskSummary>,
    pub children: Vec<lh_core::ChildSummary>,
    #[cfg(feature = "bundled")]
    pub sandbox_summary: Option<String>,
}

impl SessionState {
    pub fn new(id: &str, model: &str) -> Self {
        Self {
            id: id.to_owned(),
            transcript: Transcript::new(crate::transcript::DEFAULT_BLOCK_LIMIT),
            composer: Editor::new(),
            menu: None,
            running_turn: false,
            queued: 0,
            turn_started_ms: None,
            model: model.to_owned(),
            read_only: false,
            generation: GenerationStats::default(),
            ctx_used: None,
            ctx_window: None,
            last_cache_hit: None,
            has_request: false,
            tasks: Vec::new(),
            children: Vec::new(),
            #[cfg(feature = "bundled")]
            sandbox_summary: None,
        }
    }

    pub fn record_request_usage(&mut self, usage: Option<lh_core::Usage>, duration_ms: u64) {
        self.has_request = true;
        if let Some(usage) = usage {
            self.generation.record(usage.output, duration_ms);
            let total_input = usage.total_input();
            self.ctx_used = Some(total_input.saturating_add(usage.output));
            self.last_cache_hit = if total_input > 0 {
                Some(usage.cache_read as f64 / total_input as f64)
            } else {
                None
            };
        } else {
            self.last_cache_hit = None;
        }
    }
}

pub enum Overlay {
    Approval {
        view: ApprovalView,
        answer: oneshot::Sender<Answer>,
        scroll: usize,
    },
    Config(Box<ConfigSurface>),
    Skills(Box<crate::skills::SkillsView>),
    SessionPicker(SessionPicker),
    ModelEffort(Box<ModelEffortPicker>),
    Login(LoginFlow),
    ExtensionSetup(Box<crate::extension_setup::ExtensionSetupFlow>),
    Onboarding(Box<crate::onboarding::OnboardingFlow>),
    Help {
        scroll: usize,
    },
    Diff {
        diff: Diff,
        scroll: usize,
    },
    Tree(Box<TreeState>),
    Plan(Box<crate::plans::PlanEditor>),
    Btw(Box<crate::btw::BtwOverlay>),
    Context {
        report: Box<lh_core::ContextReport>,
        totals: Option<lh_core::UsageTotals>,
        scroll: usize,
    },
    StudyOffer(crate::modes::StudyOffer),
    TaskOutput {
        task: crate::tasks::TaskOutput,
        scroll: usize,
    },
    Subtask(crate::subtask::SubtaskFlow),
    Workflow(crate::workflows::WorkflowFlow),
    Research(crate::research::ResearchFlow),
    Trust {
        name: String,
        summary: String,
        answer: oneshot::Sender<bool>,
        selection: crate::selection::Selection,
        scroll: usize,
    },
}

impl Overlay {
    pub fn is_full_screen(&self) -> bool {
        !matches!(
            self,
            Self::Approval { .. }
                | Self::Trust { .. }
                | Self::ModelEffort(_)
                | Self::StudyOffer(_)
        )
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GenerationStats {
    pub total_output: u64,
    pub total_duration_ms: u64,
}

impl GenerationStats {
    pub fn rate(&self) -> Option<f64> {
        if self.total_duration_ms == 0 || self.total_output == 0 {
            None
        } else {
            Some(self.total_output as f64 / (self.total_duration_ms as f64 / 1000.0))
        }
    }

    pub fn record(&mut self, output: u64, duration_ms: u64) {
        self.total_output += output;
        self.total_duration_ms += duration_ms;
    }

    pub fn from_totals(totals: lh_core::UsageTotals) -> Self {
        Self {
            total_output: totals.total_output(),
            total_duration_ms: totals.turn.generation_ms
                + totals.side.generation_ms
                + totals.summary.generation_ms
                + totals.child.generation_ms
                + totals.research.generation_ms,
        }
    }
}

pub struct AppState {
    pub tabs: Tabs,
    pub sessions: HashMap<String, SessionState>,
    pub overlay: Option<Overlay>,
    pub pending_approvals: VecDeque<(ApprovalView, oneshot::Sender<Answer>)>,
    pub suspended_overlay: Option<Box<Overlay>>,
    pub footer: crate::tasks::FooterState,
    pub theme: Theme,
    pub keymap: Keymap,
    pub notifications_enabled: bool,
    pub terminal_focused: bool,
    pub width: u16,
    pub height: u16,
    pub running: bool,
    pub toast: Option<Toast>,
    pub brief_mode: bool,
    pub copy_mode: bool,
    pub alt_screen: bool,
    pub tick: u64,
    pub last_notification_ms: Option<u64>,
    pub last_empty_esc_ms: Option<u64>,
    pub last_ctrl_c_ms: Option<u64>,
    pub drag_selection: Option<DragSelection>,
    pub screen_selection: Option<ScreenSelection>,
    pub hover_target: Option<crate::ui::HitTarget>,
    pub active_scrollbar_drag: Option<crate::ui::ScrollbarZone>,
    pub scope_policy: crate::config::ScopePolicy,
    pub mode: String,
    pub study: crate::modes::StudyPhase,
    pub auto_study: lh_core::AutoStudy,
    pub reviewer_model_configured: bool,
    pub reviewer_model: Option<String>,
    pub edit_mode: String,
    pub edit_apply_model: Option<String>,
    pub subagent_runner: String,
    pub subagent_general_enabled: bool,
    pub acp_agents: Vec<AcpAgentSummary>,
    pub extensions: Vec<ExtensionSummary>,
    pub pending_onboarding: Option<crate::onboarding::OnboardingFlow>,
    pub workspace_name: String,
    pub providers: Vec<crate::login::ProviderChoice>,
    pub current_provider: String,
    pub thinking: f64,
    pub workspace_root: PathBuf,
    pub home: PathBuf,
    pub skills: lh_core::SkillCatalog,
    pub file_completion_request_id: u64,
}

impl AppState {
    pub fn active_session(&self) -> Option<&SessionState> {
        self.tabs.active_id().and_then(|id| self.sessions.get(id))
    }

    pub fn active_session_mut(&mut self) -> Option<&mut SessionState> {
        let id = self.tabs.active_id()?.to_owned();
        self.sessions.get_mut(&id)
    }

    pub fn set_toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        self.toast = Some(Toast::temporary(text, kind, 4500));
    }

    pub fn set_sticky_toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        self.toast = Some(Toast::sticky(text, kind));
    }

    pub fn clear_expired_toast(&mut self) {
        let now = crate::engine::now_ms().0.max(0) as u64;
        if self
            .toast
            .as_ref()
            .and_then(|toast| toast.expires_at_ms)
            .is_some_and(|exp| now >= exp)
        {
            self.toast = None;
        }
    }
}
