use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
};

use lh_core::api::tools::{Answer, QuestionAnswer};
use tokio::sync::oneshot;

pub use super::event::{
    ConfigOpenTarget, EngineMessage, PendingSessionAction, SessionOpened, TurnOutcome,
};
use crate::{
    approval::ApprovalView,
    composer::{Editor, Menu},
    config::{ConfigSurface, ExtensionSummary},
    keymap::Keymap,
    login::LoginFlow,
    models::ModelEffortPicker,
    question::QuestionView,
    sessions::SessionPicker,
    terminal::ScreenSelection,
    theme::Theme,
    transcript::{DragSelection, Transcript},
    tree::TreeState,
    ui::{approval_grace_deadline_ms, is_approval_in_grace},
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

pub struct SessionState {
    pub id: String,
    pub title: String,
    pub transcript: Transcript,
    pub composer: Editor,
    pub menu: Option<Menu>,
    pub running_turn: bool,
    pub active_slash_runs: usize,
    pub running_compactions: usize,
    pub queued: usize,
    pub turn_started_ms: Option<i64>,
    pub model: String,
    pub read_only: bool,
    pub generation: GenerationStats,
    pub ctx_used: Option<u64>,
    pub ctx_window: Option<u64>,
    pub last_cache_hit: Option<f64>,
    pub has_request: bool,
    pub tasks: Vec<lh_core::api::session::TaskSummary>,
    pub children: Vec<lh_core::api::session::ChildSummary>,
    pub sandbox_summary: Option<String>,
}

impl SessionState {
    pub fn new(id: &str, model: &str) -> Self {
        Self {
            id: id.to_owned(),
            title: String::new(),
            transcript: Transcript::new(crate::transcript::DEFAULT_BLOCK_LIMIT),
            composer: Editor::new(),
            menu: None,
            running_turn: false,
            active_slash_runs: 0,
            running_compactions: 0,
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
            sandbox_summary: None,
        }
    }

    pub fn record_request_usage(
        &mut self,
        usage: Option<lh_core::api::models::Usage>,
        duration_ms: u64,
    ) {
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
        opened_at_ms: u64,
    },
    Question {
        view: Box<QuestionView>,
        answer: oneshot::Sender<QuestionAnswer>,
        opened_at_ms: u64,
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
    Tree(Box<TreeState>),
    Plan(Box<crate::plans::PlanEditor>),
    Btw(Box<crate::btw::BtwOverlay>),
    Context {
        report: Box<lh_core::api::session::ContextReport>,
        totals: Option<lh_core::api::session::UsageTotals>,
        scroll: usize,
    },
    TaskOutput {
        task: crate::tasks::TaskOutput,
        scroll: usize,
    },
    Subtask(crate::subtask::SubtaskFlow),
    DynamicWorkflow(crate::dynamic_workflows::DynamicWorkflowFlow),
    DeepResearch(crate::deep_research::DeepResearchFlow),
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
                | Self::Question { .. }
                | Self::Trust { .. }
                | Self::ModelEffort(_)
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

    pub fn from_totals(totals: lh_core::api::session::UsageTotals) -> Self {
        Self {
            total_output: totals.total_output(),
            total_duration_ms: totals.turn.generation_ms
                + totals.side.generation_ms
                + totals.summary.generation_ms
                + totals.child.generation_ms
                + totals.deep_research.generation_ms,
        }
    }
}

pub struct AppState {
    pub active_id: String,
    pub view_stack: Vec<String>,
    pub sessions: HashMap<String, SessionState>,
    pub overlay_stack: Vec<Overlay>,
    pub pending_approvals: VecDeque<(ApprovalView, oneshot::Sender<Answer>)>,
    pub pending_questions: VecDeque<(QuestionView, oneshot::Sender<QuestionAnswer>)>,
    pub footer: crate::tasks::FooterState,
    pub theme: Theme,
    pub keymap: Keymap,
    pub width: u16,
    pub height: u16,
    pub running: bool,
    pub toast: Option<Toast>,
    pub brief_mode: bool,
    pub alt_screen: bool,
    pub tick: u64,
    pub last_empty_esc_ms: Option<u64>,
    pub last_ctrl_c_ms: Option<u64>,
    pub drag_selection: Option<DragSelection>,
    pub screen_selection: Option<ScreenSelection>,
    pub hover_target: Option<crate::ui::HitTarget>,
    pub active_scrollbar_drag: Option<crate::ui::ScrollZone>,
    pub scope_policy: crate::config::ScopePolicy,
    pub mode: String,
    pub reviewer_model_configured: bool,
    pub reviewer_model: Option<String>,
    pub edit_mode: String,
    pub edit_apply_model: Option<String>,
    pub subagent_general_enabled: bool,
    pub extensions: Vec<ExtensionSummary>,
    pub workspace_name: String,
    pub providers: Vec<crate::login::ProviderChoice>,
    pub current_provider: String,
    pub thinking: f64,
    pub workspace_root: PathBuf,
    pub home: PathBuf,
    pub skills: lh_core::api::skills::SkillCatalog,
    pub file_completion_request_id: u64,
    pub child_view_refreshed_ms: u64,
    pub child_view_generation: u64,
}

impl AppState {
    pub fn active_overlay(&self) -> Option<&Overlay> {
        self.overlay_stack.last()
    }

    pub fn active_overlay_mut(&mut self) -> Option<&mut Overlay> {
        self.overlay_stack.last_mut()
    }

    pub fn has_overlay(&self) -> bool {
        !self.overlay_stack.is_empty()
    }

    pub fn push_overlay(&mut self, overlay: Overlay) {
        self.overlay_stack.push(overlay);
    }

    pub fn pop_overlay(&mut self) -> Option<Overlay> {
        self.overlay_stack.pop()
    }

    pub fn replace_overlay(&mut self, overlay: Overlay) {
        if self.overlay_stack.is_empty() {
            self.overlay_stack.push(overlay);
        } else if let Some(top) = self.overlay_stack.last_mut() {
            *top = overlay;
        }
    }

    pub fn clear_overlays(&mut self) {
        self.overlay_stack.clear();
    }

    pub fn find_onboarding_mut(&mut self) -> Option<&mut crate::onboarding::OnboardingFlow> {
        self.overlay_stack.iter_mut().rev().find_map(|overlay| {
            if let Overlay::Onboarding(flow) = overlay {
                Some(flow.as_mut())
            } else {
                None
            }
        })
    }

    pub fn drop_suspended_onboarding(&mut self) {
        self.overlay_stack
            .retain(|overlay| !matches!(overlay, Overlay::Onboarding(_)));
    }

    pub fn approval_grace_deadline_ms(&self, now_ms: u64) -> Option<u64> {
        let opened_at_ms = match self.active_overlay() {
            Some(Overlay::Approval { opened_at_ms, .. }) => *opened_at_ms,
            Some(Overlay::Question {
                view, opened_at_ms, ..
            }) if !view.is_editing_text() => *opened_at_ms,
            _ => return None,
        };
        is_approval_in_grace(opened_at_ms, now_ms).then(|| approval_grace_deadline_ms(opened_at_ms))
    }

    pub fn active_session(&self) -> Option<&SessionState> {
        self.sessions.get(&self.active_id)
    }

    pub fn active_session_mut(&mut self) -> Option<&mut SessionState> {
        let id = self.active_id.clone();
        self.sessions.get_mut(&id)
    }

    pub fn viewing_child(&self) -> bool {
        !self.view_stack.is_empty()
    }

    pub fn root_session_id(&self) -> &str {
        self.view_stack.first().unwrap_or(&self.active_id)
    }

    pub fn collapse_view_chain(&mut self, keep: &str) {
        self.child_view_generation = self.child_view_generation.wrapping_add(1);
        let mut chain = std::mem::take(&mut self.view_stack);
        chain.push(self.active_id.clone());
        for id in chain {
            if id != keep {
                self.sessions.remove(&id);
            }
        }
    }

    pub fn child_view_label(&self) -> Option<String> {
        if self.view_stack.is_empty() {
            return None;
        }
        let root = self.root_session_id();
        let found = self.sessions.get(root).and_then(|root_state| {
            root_state
                .children
                .iter()
                .find(|child| child.child_id.as_str() == self.active_id)
                .map(|child| child.label.clone())
        });
        found.or_else(|| {
            self.active_session().and_then(|session| {
                if session.title.is_empty() {
                    None
                } else {
                    Some(session.title.clone())
                }
            })
        })
    }

    pub fn switching_busy(&self) -> bool {
        let root = self.root_session_id();
        self.sessions.get(root).is_some_and(|session| {
            session.running_turn
                || session.turn_started_ms.is_some()
                || session.active_slash_runs > 0
                || session
                    .tasks
                    .iter()
                    .any(|task| task.state == lh_core::api::session::TaskState::Running)
                || session
                    .children
                    .iter()
                    .any(|child| child.state == lh_core::api::session::TaskState::Running)
        })
    }

    pub fn set_toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        self.toast = Some(Toast::temporary(text, kind, 4500));
    }

    pub fn set_sticky_toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        self.toast = Some(Toast::sticky(text, kind));
    }

    pub fn clear_expired_toast(&mut self) -> bool {
        let now = crate::engine::now_ms().0.max(0) as u64;
        if self
            .toast
            .as_ref()
            .and_then(|toast| toast.expires_at_ms)
            .is_some_and(|exp| now >= exp)
        {
            self.toast = None;
            true
        } else {
            false
        }
    }
}
