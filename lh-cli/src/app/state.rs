use crate::ui::TextScroll;
use std::{collections::HashMap, path::PathBuf};

pub use super::{
    event::{ConfigOpenTarget, EngineMessage, PendingSessionAction, SessionOpened, TurnOutcome},
    session_state::{GenerationStats, SessionState},
};
use crate::{
    config::{ConfigSurface, ExtensionSummary},
    keymap::Keymap,
    login::LoginFlow,
    models::ModelEffortPicker,
    sessions::SessionPicker,
    terminal::ScreenSelection,
    theme::Theme,
    transcript::DragSelection,
    tree::TreeState,
    user_requests::{RequestFocus, UserRequest, UserRequests},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

const TOAST_MIN_MS: u64 = 4500;
const TOAST_MS_PER_CHARACTER: u64 = 75;

#[derive(Clone, Debug)]
pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub expires_at_ms: Option<u64>,
}

impl ToastKind {
    pub fn is_problem(self) -> bool {
        matches!(self, Self::Warning | Self::Error)
    }
}

impl Toast {
    pub fn readable(text: impl Into<String>, kind: ToastKind) -> Self {
        let text = text.into();
        let reading_time_ms =
            TOAST_MIN_MS.max(text.chars().count() as u64 * TOAST_MS_PER_CHARACTER);
        Self::temporary(text, kind, reading_time_ms)
    }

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

pub enum Overlay {
    Config(Box<ConfigSurface>),
    Skills(Box<crate::skills::SkillsView>),
    SessionPicker(SessionPicker),
    ModelEffort(Box<ModelEffortPicker>),
    Login(LoginFlow),
    ExtensionSetup(Box<crate::extension_setup::ExtensionSetupFlow>),
    Onboarding(Box<crate::onboarding::OnboardingFlow>),
    Help {
        scroll: TextScroll,
    },
    Tree(Box<TreeState>),
    Plan(Box<crate::plans::PlanEditor>),
    Btw(Box<crate::btw::BtwOverlay>),
    Context {
        report: Box<lh_core::api::session::ContextReport>,
        totals: Option<lh_core::api::session::UsageTotals>,
        scroll: TextScroll,
    },
    TaskOutput {
        task: crate::tasks::TaskOutput,
        scroll: TextScroll,
    },
    Subtask(crate::subtask::SubtaskFlow),
    DynamicWorkflow(Box<crate::dynamic_workflows::DynamicWorkflowFlow>),
    DynamicWorkflowText {
        run: Box<lh_core::api::dynamic_workflows::DynamicWorkflowRunDetails>,
        scroll: TextScroll,
    },
}

impl Overlay {
    pub fn is_full_screen(&self) -> bool {
        !matches!(self, Self::ModelEffort(picker)
            if picker.continuation != crate::models::PickerContinuation::ReturnToOnboarding)
    }
}

pub struct AppState {
    pub active_id: String,
    pub view_stack: Vec<String>,
    pub sessions: HashMap<String, SessionState>,
    pub overlay_stack: Vec<Overlay>,
    pub overlays_behind_child_view: Vec<Overlay>,
    pub user_requests: UserRequests,
    pub footer: crate::tasks::FooterState,
    pub theme: Theme,
    pub keymap: Keymap,
    pub width: u16,
    pub height: u16,
    pub running: bool,
    pub toast: Option<Toast>,
    pub brief_mode: bool,
    pub tick: u64,
    pub last_empty_esc_ms: Option<u64>,
    pub last_ctrl_c_ms: Option<u64>,
    pub drag_selection: Option<DragSelection>,
    pub screen_selection: Option<ScreenSelection>,
    pub hover_target: Option<crate::ui::HitTarget>,
    pub active_scrollbar_drag: Option<crate::ui::ScrollZone>,
    pub mode: String,
    pub reviewer_model_configured: bool,
    pub reviewer_model: Option<String>,
    pub edit_mode: String,
    pub edit_apply_model: Option<String>,
    pub subagent_general_enabled: bool,
    pub ultracode_keyword: bool,
    pub extensions: Vec<ExtensionSummary>,
    pub workspace_name: String,
    pub git_branch: Option<String>,
    pub providers: Vec<crate::login::ProviderChoice>,
    pub thinking: f64,
    pub workspace_root: PathBuf,
    pub home: PathBuf,
    pub skills: lh_core::api::skills::SkillCatalog,
    pub file_completion_request_id: u64,
    pub refreshed_ms: u64,
    pub child_view_generation: u64,
    pub leaving_asked_for: Option<String>,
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

    pub fn active_request(&self) -> Option<&UserRequest> {
        self.user_requests.current().filter(|_| !self.has_overlay())
    }

    pub fn request_focus(&self, now_ms: u64) -> Option<RequestFocus> {
        let request = self.active_request()?;
        let has_draft = self
            .active_session()
            .is_some_and(|session| !session.composer.is_empty());
        let in_draft = has_draft && !self.user_requests.draft_left;
        Some(if in_draft || self.footer.focused {
            RequestFocus::Elsewhere
        } else if request.has_begun_text() || self.user_requests.is_answerable(now_ms) {
            RequestFocus::Ready
        } else {
            RequestFocus::JustOpened
        })
    }

    pub fn take_request(&mut self, now_ms: u64) -> Option<UserRequest> {
        let (request, waited_ms) = self.user_requests.take_current(now_ms)?;
        self.leave_out_of_turn_time(waited_ms, now_ms);
        Some(request)
    }

    pub fn drop_withdrawn_requests(&mut self, now_ms: u64) {
        let waited_ms = self.user_requests.drop_withdrawn(now_ms);
        self.leave_out_of_turn_time(waited_ms, now_ms);
    }

    fn leave_out_of_turn_time(&mut self, waited_ms: u64, now_ms: u64) {
        let started = self
            .sessions
            .values_mut()
            .filter_map(|session| session.turn_started_ms.as_mut());
        for started_ms in started {
            *started_ms = started_ms
                .saturating_add_unsigned(waited_ms)
                .min(now_ms as i64);
        }
    }

    pub fn active_session(&self) -> Option<&SessionState> {
        self.sessions.get(&self.active_id)
    }

    pub fn active_session_mut(&mut self) -> Option<&mut SessionState> {
        let id = self.active_id.clone();
        self.sessions.get_mut(&id)
    }

    pub fn is_running_child(&self, session: &str) -> bool {
        self.sessions
            .values()
            .any(|parent| parent.has_running_child(session))
    }

    pub fn shown_workflow_agent(
        &self,
        session: &str,
    ) -> Option<&lh_core::api::dynamic_workflows::DynamicWorkflowAgent> {
        self.overlay_stack
            .iter()
            .chain(&self.overlays_behind_child_view)
            .filter_map(|overlay| match overlay {
                Overlay::DynamicWorkflow(flow) => flow.run.as_ref(),
                _ => None,
            })
            .flat_map(crate::dynamic_workflows::RunView::agents)
            .find(|agent| {
                agent
                    .summary
                    .child_session_id
                    .as_ref()
                    .is_some_and(|id| id.as_str() == session)
            })
    }

    pub fn viewing_child(&self) -> bool {
        !self.view_stack.is_empty()
    }

    pub fn root_session_id(&self) -> &str {
        self.view_stack.first().unwrap_or(&self.active_id)
    }

    pub fn collapse_view_chain(&mut self, keep: &str) {
        self.child_view_generation = self.child_view_generation.wrapping_add(1);
        self.overlays_behind_child_view.clear();
        let mut chain = std::mem::take(&mut self.view_stack);
        chain.push(self.active_id.clone());
        for id in chain {
            if id != keep {
                self.sessions.remove(&id);
            }
        }
    }

    pub fn show_opening_session(&mut self, id: &str, model: Option<&str>) {
        self.collapse_view_chain("");
        let no_model = rust_i18n::t!("app.no_model");
        let mut session = SessionState::new(id, model.unwrap_or(&no_model));
        session.opening = true;
        self.sessions.insert(id.to_owned(), session);
        id.clone_into(&mut self.active_id);
        self.clear_overlays();
    }

    pub fn show_root_session(&mut self, id: String) {
        self.collapse_view_chain(&id);
        self.active_id = id;
        self.clear_overlays();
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
                .map(|child| crate::ui::on_one_line(&child.label))
        });
        let of_workflow = || {
            self.shown_workflow_agent(&self.active_id)
                .map(|agent| crate::ui::on_one_line(&agent.summary.label))
        };
        found.or_else(of_workflow).or_else(|| {
            let session = self.active_session()?;
            if session.title.is_empty() {
                None
            } else {
                Some(session.title.clone())
            }
        })
    }

    pub fn set_toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        self.toast = Some(Toast::readable(text, kind));
    }

    pub fn add_to_toast(&mut self, text: &str, kind: ToastKind) {
        self.toast = Some(match self.toast.take() {
            Some(shown) => Toast::readable(format!("{}\n{text}", shown.text), shown.kind),
            None => Toast::readable(text, kind),
        });
    }

    pub fn set_sticky_toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        self.toast = Some(Toast::sticky(text, kind));
    }

    pub fn clear_interrupting_toast(&mut self) {
        let is_interrupting = |toast: &Toast| {
            ["app.interrupting", "app.interrupting_ctrl_c"]
                .iter()
                .any(|key| rust_i18n::t!(*key) == toast.text)
        };
        if self.toast.as_ref().is_some_and(is_interrupting) {
            self.toast = None;
        }
    }

    pub fn clear_expired_toast(&mut self) {
        self.clear_toast_shown_long_enough(|kind| !kind.is_problem());
    }

    pub fn clear_read_toast(&mut self) {
        self.clear_toast_shown_long_enough(ToastKind::is_problem);
    }

    fn clear_toast_shown_long_enough(&mut self, applies_to: impl Fn(ToastKind) -> bool) {
        let now = crate::engine::unix_ms();
        self.toast.take_if(|toast| {
            applies_to(toast.kind) && toast.expires_at_ms.is_some_and(|expiry| now >= expiry)
        });
    }
}
