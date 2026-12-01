use rust_i18n::t;

use super::strings;
use crate::{models::ModelEffortPicker, ui::{NavBarSpec, NavButton}};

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

    pub fn description(self) -> String {
        let key = match self {
            Self::Provider => strings::STEP_PROVIDER_DESCRIPTION,
            Self::Model => strings::STEP_MODEL_DESCRIPTION,
            Self::Permissions => strings::STEP_PERMISSIONS_DESCRIPTION,
            Self::Editing => strings::STEP_EDITING_DESCRIPTION,
            Self::Subagents => strings::STEP_SUBAGENTS_DESCRIPTION,
            Self::Extensions => strings::STEP_EXTENSIONS_DESCRIPTION,
        };
        t!(key).to_string()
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
    Nav(NavButton),
}

#[derive(Clone, Debug)]
pub struct OnboardingFlow {
    pub current: OnboardingStep,
    pub statuses: [StepStatus; 6],
    pub scroll: usize,
    pub scope: lh_core::WriteScope,
    pub status_message: Option<(String, bool)>,
    pub focus: SetupFocus,
    pub content_index: usize,
    pub model_picker: Option<ModelEffortPicker>,
    pub confirm_quit: bool,
    pub in_hub: bool,
}

impl OnboardingFlow {
    pub fn first_run(has_connected_provider: bool, has_model: bool) -> Self {
        let mut statuses = [StepStatus::Upcoming; 6];
        let current = if !has_connected_provider {
            statuses[OnboardingStep::Provider.index()] = StepStatus::Current;
            OnboardingStep::Provider
        } else if !has_model {
            statuses[OnboardingStep::Provider.index()] = StepStatus::Done;
            statuses[OnboardingStep::Model.index()] = StepStatus::Current;
            OnboardingStep::Model
        } else {
            statuses[OnboardingStep::Provider.index()] = StepStatus::Done;
            statuses[OnboardingStep::Model.index()] = StepStatus::Done;
            statuses[OnboardingStep::Permissions.index()] = StepStatus::Current;
            OnboardingStep::Permissions
        };
        Self {
            current,
            statuses,
            focus: SetupFocus::Content,
            content_index: 0,
            model_picker: None,
            confirm_quit: false,
            in_hub: true,
            scroll: 0,
            scope: lh_core::WriteScope::Project,
            status_message: None,
        }
    }

    pub fn manual(has_connected_provider: bool, has_model: bool) -> Self {
        let mut flow = Self::first_run(has_connected_provider, has_model);
        flow.statuses = [StepStatus::Upcoming; 6];
        if has_connected_provider {
            flow.statuses[OnboardingStep::Provider.index()] = StepStatus::Done;
        }
        if has_model {
            flow.statuses[OnboardingStep::Model.index()] = StepStatus::Done;
        }
        flow.current = OnboardingStep::Provider;
        flow.statuses[OnboardingStep::Provider.index()] = StepStatus::Current;
        flow
    }

    pub fn status_of(&self, step: OnboardingStep) -> StepStatus {
        self.statuses[step.index()]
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

    pub fn nav_spec(&self, has_provider: bool, has_model: bool) -> NavBarSpec {
        NavBarSpec {
            show_back: self.current.prev().is_some(),
            show_skip: matches!(self.current, OnboardingStep::Permissions | OnboardingStep::Editing | OnboardingStep::Subagents),
            is_last: self.current == OnboardingStep::Extensions,
            can_advance: self.can_advance(has_provider, has_model),
            focused: match self.focus {
                SetupFocus::Nav(button) => Some(button),
                SetupFocus::Content => None,
            },
        }
    }

    pub fn nav_buttons(&self) -> Vec<NavButton> {
        let mut buttons = Vec::new();
        if self.current.prev().is_some() {
            buttons.push(NavButton::Back);
        }
        if matches!(self.current, OnboardingStep::Permissions | OnboardingStep::Editing | OnboardingStep::Subagents) {
            buttons.push(NavButton::Skip);
        }
        if self.current == OnboardingStep::Extensions {
            buttons.push(NavButton::Finish);
        } else {
            buttons.push(NavButton::Next);
        }
        buttons
    }

    pub fn toggle_focus(&mut self) {
        self.confirm_quit = false;
        self.focus = match self.focus {
            SetupFocus::Content => {
                let default_button = if self.current == OnboardingStep::Extensions {
                    NavButton::Finish
                } else {
                    NavButton::Next
                };
                SetupFocus::Nav(default_button)
            }
            SetupFocus::Nav(_) => SetupFocus::Content,
        };
    }

    pub fn nav_left(&mut self) {
        let buttons = self.nav_buttons();
        if let SetupFocus::Nav(current) = self.focus
            && let Some(pos) = buttons.iter().position(|button| *button == current)
        {
            let next_pos = pos.saturating_sub(1);
            self.focus = SetupFocus::Nav(buttons[next_pos]);
        }
    }

    pub fn nav_right(&mut self) {
        let buttons = self.nav_buttons();
        if let SetupFocus::Nav(current) = self.focus
            && let Some(pos) = buttons.iter().position(|button| *button == current)
        {
            let next_pos = (pos + 1).min(buttons.len().saturating_sub(1));
            self.focus = SetupFocus::Nav(buttons[next_pos]);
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
        if self.content_index + 1 >= len {
            let button = if self.current == OnboardingStep::Extensions {
                NavButton::Finish
            } else {
                NavButton::Next
            };
            self.focus = SetupFocus::Nav(button);
        } else {
            self.content_index += 1;
        }
    }

    pub fn sync_content_index_for_step(&mut self, mode: &str, edit_mode: &str) {
        self.content_index = match self.current {
            OnboardingStep::Permissions => crate::onboarding::permission_modes()
                .iter()
                .position(|(candidate, _, _)| *candidate == mode)
                .unwrap_or(0),
            OnboardingStep::Editing => crate::onboarding::edit_modes()
                .iter()
                .position(|(candidate, _, _)| *candidate == edit_mode)
                .unwrap_or(0),
            _ => 0,
        };
        self.scroll = 0;
        self.confirm_quit = false;
    }


    pub fn open_step(&mut self, step: OnboardingStep) {
        self.confirm_quit = false;
        self.in_hub = false;
        self.current = step;
        self.focus = SetupFocus::Content;
        self.content_index = 0;
        self.scroll = 0;
    }

    pub fn return_to_hub(&mut self, selected_row: usize, message: Option<String>) {
        self.confirm_quit = false;
        self.in_hub = true;
        self.focus = SetupFocus::Content;
        self.content_index = selected_row.min(6);
        self.scroll = 0;
        self.model_picker = None;
        if let Some(message) = message {
            self.status_message = Some((message, false));
        }
    }

    pub fn go_next(&mut self) -> bool {
        self.confirm_quit = false;
        if self.current == OnboardingStep::Extensions {
            self.statuses[OnboardingStep::Extensions.index()] = StepStatus::Done;
            return true;
        }
        self.statuses[self.current.index()] = StepStatus::Done;
        if let Some(next) = self.current.next() {
            self.current = next;
            self.statuses[next.index()] = StepStatus::Current;
            self.focus = SetupFocus::Content;
            self.content_index = 0;
            self.scroll = 0;
        }
        false
    }

    pub fn go_back(&mut self) {
        self.confirm_quit = false;
        let Some(prev) = self.current.prev() else {
            return;
        };
        let curr_idx = self.current.index();
        if self.statuses[curr_idx] == StepStatus::Current {
            self.statuses[curr_idx] = StepStatus::Upcoming;
        }
        self.current = prev;
        self.statuses[prev.index()] = StepStatus::Current;
        self.focus = SetupFocus::Content;
        self.content_index = 0;
        self.scroll = 0;
    }

    pub fn skip_step(&mut self) {
        if !self.current.is_optional() {
            return;
        }
        self.confirm_quit = false;
        let curr_idx = self.current.index();
        self.statuses[curr_idx] = StepStatus::Skipped;
        if let Some(next) = self.current.next() {
            self.current = next;
            self.statuses[next.index()] = StepStatus::Current;
            self.focus = SetupFocus::Content;
            self.content_index = 0;
            self.scroll = 0;
        }
    }

    pub fn jump_to(&mut self, step: OnboardingStep) {
        self.confirm_quit = false;
        let curr_idx = self.current.index();
        if self.statuses[curr_idx] == StepStatus::Current {
            self.statuses[curr_idx] = StepStatus::Upcoming;
        }
        self.current = step;
        self.in_hub = false;
        self.statuses[step.index()] = StepStatus::Current;
        self.focus = SetupFocus::Content;
        self.content_index = 0;
        self.scroll = 0;
    }

    pub fn mark_current_done_and_focus_next(&mut self) {
        self.statuses[self.current.index()] = StepStatus::Done;
        self.focus = SetupFocus::Nav(NavButton::Next);
    }

    pub fn set_model_picker(&mut self, picker: ModelEffortPicker) {
        self.model_picker = Some(picker);
    }
}

pub fn needs_initial_setup(has_connected_provider: bool, has_model: bool) -> bool {
    !has_connected_provider || !has_model
}
