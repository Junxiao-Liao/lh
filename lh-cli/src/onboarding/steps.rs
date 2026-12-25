use rust_i18n::t;

use super::strings;
use crate::models::ModelEffortPicker;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnboardingStep {
    Provider = 0,
    Model = 1,
    Permissions = 2,
    Editing = 3,
    Subagents = 4,
    Extensions = 5,
}

impl OnboardingStep {
    pub const ALL: &'static [OnboardingStep] = &[
        Self::Provider,
        Self::Model,
        Self::Permissions,
        Self::Editing,
        Self::Subagents,
        Self::Extensions,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn number(self) -> usize {
        self.index() + 1
    }

    pub fn label(self) -> String {
        let key = match self {
            Self::Provider => strings::STEP_PROVIDER_LABEL,
            Self::Model => strings::STEP_MODEL_LABEL,
            Self::Permissions => strings::STEP_PERMISSIONS_LABEL,
            Self::Editing => strings::STEP_EDITING_LABEL,
            Self::Subagents => strings::STEP_SUBAGENTS_LABEL,
            Self::Extensions => strings::STEP_EXTENSIONS_LABEL,
        };
        t!(key).to_string()
    }

    pub fn title(self) -> String {
        let key = match self {
            Self::Provider => strings::STEP_PROVIDER_TITLE,
            Self::Model => strings::STEP_MODEL_TITLE,
            Self::Permissions => strings::STEP_PERMISSIONS_TITLE,
            Self::Editing => strings::STEP_EDITING_TITLE,
            Self::Subagents => strings::STEP_SUBAGENTS_TITLE,
            Self::Extensions => strings::STEP_EXTENSIONS_TITLE,
        };
        t!(key).to_string()
    }

    pub fn description(self) -> Option<String> {
        let key = match self {
            Self::Provider => strings::STEP_PROVIDER_DESCRIPTION,
            Self::Model => strings::STEP_MODEL_DESCRIPTION,
            Self::Permissions | Self::Editing => return None,
            Self::Subagents => strings::STEP_SUBAGENTS_DESCRIPTION,
            Self::Extensions => strings::STEP_EXTENSIONS_DESCRIPTION,
        };
        Some(t!(key).to_string())
    }

    pub fn is_required(self) -> bool {
        matches!(self, Self::Provider | Self::Model)
    }

    pub fn is_optional(self) -> bool {
        matches!(
            self,
            Self::Permissions | Self::Editing | Self::Subagents | Self::Extensions
        )
    }

    pub fn next(self) -> Option<Self> {
        Self::ALL.get(self.index() + 1).copied()
    }

    pub fn prev(self) -> Option<Self> {
        self.index()
            .checked_sub(1)
            .and_then(|idx| Self::ALL.get(idx).copied())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepStatus {
    Done,
    Current,
    Upcoming,
    Skipped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupFocus {
    Content,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitChoice {
    Stay,
    Exit,
}

#[derive(Clone, Debug)]
pub struct OnboardingFlow {
    pub current: OnboardingStep,
    pub statuses: [StepStatus; 6],
    pub scroll: usize,
    pub scope: lh_core::api::config::WriteScope,
    pub status_message: Option<(String, bool)>,
    pub focus: SetupFocus,
    pub content_index: usize,
    pub model_picker: Option<ModelEffortPicker>,
    pub quit_question: Option<QuitChoice>,
    pub in_hub: bool,
}

impl OnboardingFlow {
    pub fn first_run(has_connected_provider: bool, has_model: bool) -> Self {
        let mut statuses = [StepStatus::Upcoming; 6];
        let current = if !has_connected_provider {
            if let Some(slot) = statuses.get_mut(OnboardingStep::Provider.index()) {
                *slot = StepStatus::Current;
            }
            OnboardingStep::Provider
        } else if !has_model {
            if let Some(slot) = statuses.get_mut(OnboardingStep::Provider.index()) {
                *slot = StepStatus::Done;
            }
            if let Some(slot) = statuses.get_mut(OnboardingStep::Model.index()) {
                *slot = StepStatus::Current;
            }
            OnboardingStep::Model
        } else {
            if let Some(slot) = statuses.get_mut(OnboardingStep::Provider.index()) {
                *slot = StepStatus::Done;
            }
            if let Some(slot) = statuses.get_mut(OnboardingStep::Model.index()) {
                *slot = StepStatus::Done;
            }
            if let Some(slot) = statuses.get_mut(OnboardingStep::Permissions.index()) {
                *slot = StepStatus::Current;
            }
            OnboardingStep::Permissions
        };
        Self {
            current,
            statuses,
            focus: SetupFocus::Content,
            content_index: 0,
            model_picker: None,
            quit_question: None,
            in_hub: true,
            scroll: 0,
            scope: lh_core::api::config::WriteScope::Project,
            status_message: None,
        }
    }

    pub fn status_of(&self, step: OnboardingStep) -> StepStatus {
        self.statuses
            .get(step.index())
            .copied()
            .unwrap_or(StepStatus::Upcoming)
    }

    pub fn can_advance(&self, has_provider: bool, has_model: bool) -> bool {
        match self.current {
            OnboardingStep::Provider => has_provider,
            OnboardingStep::Model => {
                has_model
                    || self
                        .model_picker
                        .as_ref()
                        .and_then(ModelEffortPicker::highlighted_reference)
                        .is_some()
            }
            OnboardingStep::Extensions => has_provider && has_model,
            _ => true,
        }
    }

    pub fn move_content_up(&mut self, len: usize) {
        if len == 0 {
            self.content_index = 0;
            return;
        }
        self.content_index = self.content_index.checked_sub(1).unwrap_or(len - 1);
    }

    pub fn move_content_down(&mut self, len: usize) {
        if len == 0 {
            self.content_index = 0;
            return;
        }
        self.focus = SetupFocus::Content;
        self.content_index = (self.content_index + 1) % len;
    }

    pub fn sync_content_index_for_step(&mut self, mode: &str, edit_mode: &str) {
        self.content_index = match self.current {
            OnboardingStep::Permissions => crate::onboarding::permission_modes()
                .iter()
                .position(|(candidate, _)| *candidate == mode)
                .unwrap_or(0),
            OnboardingStep::Editing => crate::onboarding::edit_modes()
                .iter()
                .position(|(candidate, _)| *candidate == edit_mode)
                .unwrap_or(0),
            _ => 0,
        };
        self.scroll = 0;
        self.quit_question = None;
    }

    pub fn open_step(&mut self, step: OnboardingStep) {
        self.quit_question = None;
        self.in_hub = false;
        self.current = step;
        self.focus = SetupFocus::Content;
        self.content_index = 0;
        self.scroll = 0;
    }

    pub fn return_to_hub(&mut self, selected_row: usize, message: Option<String>) {
        self.quit_question = None;
        self.in_hub = true;
        self.focus = SetupFocus::Content;
        self.content_index = selected_row.min(6);
        self.scroll = 0;
        self.model_picker = None;
        if let Some(message) = message {
            self.status_message = Some((message, false));
        }
    }

    pub fn jump_to(&mut self, step: OnboardingStep) {
        self.quit_question = None;
        let curr_idx = self.current.index();
        if let Some(slot) = self.statuses.get_mut(curr_idx)
            && *slot == StepStatus::Current
        {
            *slot = StepStatus::Upcoming;
        }
        self.current = step;
        self.in_hub = false;
        if let Some(slot) = self.statuses.get_mut(step.index()) {
            *slot = StepStatus::Current;
        }
        self.focus = SetupFocus::Content;
        self.content_index = 0;
        self.scroll = 0;
    }

    pub fn set_model_picker(&mut self, picker: ModelEffortPicker) {
        self.model_picker = Some(picker);
    }
}

pub fn needs_initial_setup(has_connected_provider: bool, has_model: bool) -> bool {
    !has_connected_provider || !has_model
}
