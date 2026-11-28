use crate::{models::ModelEffortPicker, ui::{NavBarSpec, NavButton}};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnboardingStep {
    Provider = 0,
    Model = 1,
    Permissions = 2,
    Editing = 3,
    Subagents = 4,
    Extensions = 5,
    Review = 6,
}

impl OnboardingStep {
    pub const ALL: &'static [OnboardingStep] = &[
        Self::Provider,
        Self::Model,
        Self::Permissions,
        Self::Editing,
        Self::Subagents,
        Self::Extensions,
        Self::Review,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn number(self) -> usize {
        self.index() + 1
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Provider => "Provider",
            Self::Model => "Model",
            Self::Permissions => "Permissions",
            Self::Editing => "Editing",
            Self::Subagents => "Subagents",
            Self::Extensions => "Extensions",
            Self::Review => "Review",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Provider => "Connect a provider",
            Self::Model => "Choose your primary model",
            Self::Permissions => "Review permission mode",
            Self::Editing => "Choose file editing mode",
            Self::Subagents => "Configure subagents",
            Self::Extensions => "Installed extensions",
            Self::Review => "Review setup",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Provider => {
                "Sign in to an installed provider, enter an API key, or add a custom provider."
            }
            Self::Model => {
                "This is your primary model. Reviewer, edit apply, subagents, workflows and research inherit it unless you override them."
            }
            Self::Permissions => {
                "Choose when lh asks for confirmation, auto-reviews risky commands, or runs unchecked."
            }
            Self::Editing => {
                "Pick how file edits are applied (exact, hashline, search_replace, patch, or lazy)."
            }
            Self::Subagents => {
                "Enabling an agent adds it as a subagent backend. lh starts the binary only when a subtask uses it."
            }
            Self::Extensions => {
                "Inspect installed providers, tools, and official ACP agent extensions."
            }
            Self::Review => {
                "Review your selections. Press enter on any row to jump back and edit, or finish to start."
            }
        }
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
    pub statuses: [StepStatus; 7],
    pub focus: SetupFocus,
    pub content_index: usize,
    pub model_picker: Option<ModelEffortPicker>,
    pub confirm_quit: bool,
}

impl OnboardingFlow {
    pub fn new(has_connected_provider: bool, has_model: bool) -> Self {
        let mut statuses = [StepStatus::Upcoming; 7];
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
        }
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
            OnboardingStep::Review => has_provider && has_model,
            _ => true,
        }
    }

    pub fn nav_spec(&self, has_provider: bool, has_model: bool) -> NavBarSpec {
        NavBarSpec {
            show_back: self.current.prev().is_some(),
            show_skip: self.current.is_optional(),
            is_last: self.current == OnboardingStep::Review,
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
        if self.current.is_optional() {
            buttons.push(NavButton::Skip);
        }
        if self.current == OnboardingStep::Review {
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
                let default_button = if self.current == OnboardingStep::Review {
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
        self.content_index = (self.content_index + 1) % len;
    }

    pub fn go_next(&mut self) -> bool {
        self.confirm_quit = false;
        if self.current == OnboardingStep::Review {
            self.statuses[OnboardingStep::Review.index()] = StepStatus::Done;
            return true;
        }
        self.statuses[self.current.index()] = StepStatus::Done;
        if let Some(next) = self.current.next() {
            self.current = next;
            self.statuses[next.index()] = StepStatus::Current;
            self.focus = if next == OnboardingStep::Review {
                SetupFocus::Nav(NavButton::Finish)
            } else {
                SetupFocus::Content
            };
            self.content_index = 0;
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
            self.focus = if next == OnboardingStep::Review {
                SetupFocus::Nav(NavButton::Finish)
            } else {
                SetupFocus::Content
            };
            self.content_index = 0;
        }
    }

    pub fn jump_to(&mut self, step: OnboardingStep) {
        self.confirm_quit = false;
        let curr_idx = self.current.index();
        if self.statuses[curr_idx] == StepStatus::Current {
            self.statuses[curr_idx] = StepStatus::Upcoming;
        }
        self.current = step;
        self.statuses[step.index()] = StepStatus::Current;
        self.focus = SetupFocus::Content;
        self.content_index = 0;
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
